# SPDX-License-Identifier: MPL-2.0
# Makes the package for the Microsoft Store (.msix) from the Windows download, which package.sh has made before.
#
#   pack.ps1 -Zip dist\perfect-sdr-v1.2.3-windows-x86_64.zip -Out store -Name NAME -Publisher CN=... -PublisherName "..."
#
# The three values are on the page "Product identity" of the app in Partner Center. The Store signs the package itself,
# so this one has no signature, and Windows installs it from nowhere else.
#
#   pack.ps1 -Zip ... -Out trial -Try
#
# makes a package that names nobody, signs it with a certificate made for this run, installs it and looks whether the
# app works in it. For the release workflow, not for a computer at home: it trusts that certificate for the whole computer.
#
# Needs the Windows SDK. Written for Windows PowerShell 5.1, which knows the commands for packages and certificates.
param(
    [Parameter(Mandatory = $true)][string]$Zip,
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$Name = 'PerfectSDR.Trial',
    [string]$Publisher = 'CN=Perfect SDR trial',
    [string]$PublisherName = 'Perfect SDR trial',
    [switch]$Try
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3
$here = $PSScriptRoot

# Runs a program of the Windows SDK and stops if it fails.
function Invoke-Sdk([string]$program) {
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $found = Get-ChildItem $kits -Directory -Filter '10.*' |
        Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName "x64\$program.exe" } |
        Where-Object { Test-Path $_ } |
        Select-Object -First 1
    if (-not $found) { throw "$program.exe of the Windows SDK is missing" }
    & $found @args
    if ($LASTEXITCODE -ne 0) { throw "$program failed with $LASTEXITCODE" }
}

$work = Join-Path ([IO.Path]::GetTempPath()) "perfect-sdr-msix-$PID"
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
$layout = Join-Path $work 'layout'
Expand-Archive -Path $Zip -DestinationPath (Join-Path $work 'zip')
# The zip has one folder, named like itself.
Move-Item (Get-ChildItem (Join-Path $work 'zip') -Directory | Select-Object -First 1).FullName $layout
Copy-Item (Join-Path $here 'assets') (Join-Path $layout 'assets') -Recurse

# A package wants four numbers. The Store refuses a first one of 0 and keeps the last one for itself, so 0.109.2
# becomes 1.109.2.0 and 1.0.0 becomes 2.0.0.0. It only has to rise with every version.
$said = (& (Join-Path $layout 'perfect-sdr.exe') --version | Out-String).Trim()
if ($said -notmatch '^perfect-sdr (\d+)\.(\d+)\.(\d+)') { throw "No version in: $said" }
$version = "$([int]$Matches[1] + 1).$($Matches[2]).$($Matches[3]).0"

$escape = { param($text) [Security.SecurityElement]::Escape($text) }
$manifest = [IO.File]::ReadAllText((Join-Path $here 'AppxManifest.xml'))
$manifest = $manifest.Replace('@NAME@', (& $escape $Name)).Replace('@PUBLISHER@', (& $escape $Publisher))
$manifest = $manifest.Replace('@PUBLISHER_NAME@', (& $escape $PublisherName)).Replace('@VERSION@', $version)
[IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'), $manifest)

# The index tells Windows which logo fits which size and scale. Without the part "packaging" it stays one file.
$config = Join-Path $work 'priconfig.xml'
Invoke-Sdk makepri createconfig /cf $config /dq en-US /o
$xml = [xml](Get-Content $config -Raw)
foreach ($node in @($xml.SelectNodes('//packaging'))) { [void]$node.ParentNode.RemoveChild($node) }
$xml.Save($config)
Invoke-Sdk makepri new /pr $layout /cf $config /mn (Join-Path $layout 'AppxManifest.xml') /of (Join-Path $layout 'resources.pri') /o

New-Item $Out -ItemType Directory -Force | Out-Null
$zipName = [IO.Path]::GetFileNameWithoutExtension($Zip)
$msix = Join-Path (Resolve-Path $Out) "$zipName.msix"
Invoke-Sdk makeappx pack /o /d $layout /p $msix
Write-Host "Packed $msix as version $version of $Name"
if (-not $Try) {
    Remove-Item $work -Recurse -Force
    return
}

# From here on: the trial.
$certificate = New-SelfSignedCertificate -Type Custom -Subject $Publisher -KeyUsage DigitalSignature `
    -FriendlyName 'Perfect SDR trial' -CertStoreLocation Cert:\CurrentUser\My `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
$file = Join-Path $work 'trial.cer'
Export-Certificate -Cert $certificate -FilePath $file | Out-Null
Import-Certificate -FilePath $file -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
Invoke-Sdk signtool sign /fd SHA256 /sha1 $certificate.Thumbprint $msix
Add-AppxPackage -Path $msix
$package = Get-AppxPackage -Name $Name
if (-not $package) { throw 'Windows does not know the package after installing it' }
Write-Host "Installed $($package.PackageFullName) in $($package.InstallLocation)"

# The names that work in a terminal.
$aliases = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps'
$app = Join-Path $aliases 'perfect-sdr.exe'
foreach ($one in 'perfect-sdr', 'perfect-sdr-station') {
    $answer = (& (Join-Path $aliases "$one.exe") --version | Out-String).Trim()
    Write-Host $answer
    if (-not $answer.StartsWith("$one ")) { throw "$one does not start from the package: $answer" }
}

$answer = (& $app --station --version | Out-String).Trim()
if (-not $answer.StartsWith('perfect-sdr-station ')) { throw "--station does not start the station: $answer" }

# The app itself, with the server for other programs, which tells how it sees itself.
$folder = Join-Path $env:APPDATA 'perfect-sdr'
if (Test-Path $folder) { throw "$folder is there already, so nothing can be told from it" }
$log = Join-Path $work 'app.log'
$running = Start-Process $app -ArgumentList '--mute', '--mcp' -PassThru -RedirectStandardOutput $log `
    -RedirectStandardError (Join-Path $work 'app-errors.log')
$ask = '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"update","arguments":{}}}'
$answer = $null
foreach ($second in 1..90) {
    Start-Sleep 1
    try {
        $answer = (Invoke-WebRequest 'http://127.0.0.1:7373/mcp' -Method Post -Body $ask -UseBasicParsing `
                -ContentType 'application/json' -Headers @{ Accept = 'application/json, text/event-stream' }).Content
        break
    } catch {
        if ($second -eq 90) { Get-Content $log, (Join-Path $work 'app-errors.log') -ErrorAction SilentlyContinue; throw }
    }
}
Write-Host $answer
# It must leave new versions to the Store, and never put one in its own place.
if ($answer -notmatch 'Microsoft Store') { throw 'The app does not notice that it is in a package' }
$started = Get-Process perfect-sdr -ErrorAction SilentlyContinue
if (-not $started) { throw 'The app did not stay open' }
Write-Host "Runs from $($started[0].Path)"
if ($started[0].Path -notlike "$($package.InstallLocation)*") { throw 'Another perfect-sdr is running' }

# Settings and logbook have to be where the download from GitHub keeps them, not in a copy that is deleted with the app.
$settings = Join-Path $folder 'desktop.conf'
foreach ($second in 1..30) { if (Test-Path $settings) { break }; Start-Sleep 1 }
$started | Stop-Process -Force
$private = Join-Path $env:LOCALAPPDATA "Packages\$($package.PackageFamilyName)\LocalCache\Roaming\perfect-sdr"
Get-ChildItem $folder -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "  $($_.FullName)" }
if (Test-Path $private) { throw "Windows keeps the settings in $private, which is deleted with the app" }
if (-not (Test-Path $settings)) { throw "No settings in $folder" }

Remove-AppxPackage -Package $package.PackageFullName
if (-not (Test-Path $settings)) { throw 'Removing the app has deleted the settings' }
Remove-Item "Cert:\LocalMachine\TrustedPeople\$($certificate.Thumbprint)", "Cert:\CurrentUser\My\$($certificate.Thumbprint)"
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
Write-Host 'The package works.'
