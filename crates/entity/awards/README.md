# Award files

Each award is a file. The ones here come with the app. Your own ones go into the folder `awards` beside the settings of the app, with
a name that ends with `.toml`; one with the name of a file here takes its place. The app says what is wrong with a file, and it can
make and change these files with a form.

```toml
name = "My grid squares on 2 m"
short = "2 m squares"
about = "Shown above the numbers."
link = "https://example.org/rules"
counts = "grid"
need = 50
levels = [100, 150]
bands = ["2 m"]
confirm = ["card", "LoTW"]

[[rows]]
label = "With 5 W"
need = 25
where = ["TX_PWR at most 5"]
```

`name`, `short` and `counts` are needed, the rest can be left out.

## What is counted

| Name | What it says |
|---|---|
| `counts` | What is collected, see below |
| `also` | A list of what counts besides, such as `["cq_zone"]` for countries and zones together |
| `field` | With `counts = "field"` the name of the field of ADIF, such as `"ARRL_SECT"`. Commas in it separate several |
| `grid_places` | How exact grid squares are: `2` for fields such as JO, `4` (usual) or `6` |
| `per_band` | `true` counts everything once on each band |
| `contacts`, `per_day` | How many contacts each thing needs, and whether on one day |

`counts` can be `entity` (DXCC), `european` (WAE), `cq_country` (DXCC, with Sicily, African Italy, Shetland, Bear Island, European
Turkey and the UN in Vienna by themselves), `cq_zone`, `itu_zone`, `continent`, `state`, `county`, `grid`, `iota`, `pota`, `sota`, `wwff`,
`dok`, `prefix`, `call`, `jcc`, `jcg`, `ku` and `aja` (cities, guns and wards of Japan by the number that stands as county, and all
three), `japan_area` (the ten call areas of Japan), `field` (any field), and of your own place `own_pota`, `own_sota`, `own_wwff`,
`own_grid`.

## How many are needed

| Name | What it says |
|---|---|
| `need`, `levels` | How many the first class needs, and the higher ones |
| `need_on` | A table with other numbers for one band or mode, such as `"160 m" = 50` or `CW = 300` |
| `each_band` | `true` needs `need` on each of `bands` |
| `band_need` | A table with a number for each band, for awards that are given only for single bands |
| `split` | Which lines the table of totals has: some of `"class"` (Phone, CW, Digital), `"mode"` (SSB, RTTY, FT8 ...) and `"band"`. All, if it is left out |

## Which contacts count

| Name | What it says |
|---|---|
| `bands` | Only these, such as `"20 m"`, `"70 cm"` or `"Satellite"` |
| `without` | All bands but these |
| `modes` | Only these: the kinds `"Phone"`, `"CW"`, `"Digital"`, and single ones such as `"FT8"`, `"RTTY"` or `"AM"` |
| `satellites` | `"yes"`, `"no"`, `"only"`, or `"apart"` for contacts that count in the line for satellites and nowhere else |
| `repeaters` | `true` counts contacts through repeaters on the ground and the internet, which hardly any sponsor does |
| `within` | Only stations in these countries, as DXCC numbers |
| `deleted` | `"no"` leaves out countries that are not in the DXCC list any more |
| `where` | A list of conditions, which must all be true, see below |
| `since`, `until` | The first and the last day that count, such as `"1945-11-15"` |
| `year` | `"each"` for an award that begins again every year, or one year such as `2026` |
| `confirm` | What confirms a contact: `"card"`, `"LoTW"`, `"eQSL"`, `"DCL"`. Without it no confirmation is needed |
| `credit` | How the names of its credits begin in the fields CREDIT_SUBMITTED and CREDIT_GRANTED of ADIF |

A condition is a field of ADIF, then `is`, `is not`, `at most`, `at least`, `begins with` or `ends with`, then what it is compared
with. ` or ` separates several things to compare with.

```toml
where = ["TX_PWR at most 5", "PROP_MODE is EME or MS", "OPERATOR begins with DL", "CONT is EU"]
```

An empty field is never at most or at least something: who did not write down the power may have had more. `CONT`, `DXCC`, `CQZ` and
`ITUZ` are known from the callsign if they are not in the log.

## What there is

If it is known, the app shows what is missing, and mistakes in the log do not count.

| Name | What it says |
|---|---|
| `items` | A table with everything there is and its names |
| `numbers` | The same for numbers from 1 to this one |
| `items_file` | The same in a file beside the award, for long lists. A line for each: its key, a comma or a tab, its name. Lines with `#` in front are remarks |
| `same` | A table of things that count as another one |
| `list` | Where the names are: `"IOTA"`, `"POTA"`, `"SOTA"`, `"WWFF"`, `"JCC"` or `"JCG"`, which the app loads when you ask for it |
| `complete` | `true` if everything there is stands in that list |
| `points` | `true` counts the points in that list, once a day for each thing |

Counties are found however they are written: `MO,St. Louis`, `MO,Saint Louis County`, or `Saint Louis` with the state in its own field.

## Endorsements

Each `[[rows]]` is a line in the table of totals with its own conditions. It needs a `label` and can have `need`, `levels`, `bands`,
`modes`, `satellites`, `where`, `since`, `until` and `credit`, the whole name of its credit. What the award says counts too. Without
`need` it is the number of the award. They stand at the end of the file.

## Where the lists come from

- `usa-ca.csv`: the counties of the [US Census Bureau](https://www2.census.gov/geo/docs/reference/codes2020/national_county2020.txt),
  which are in the public domain. CQ counts 3077: without the independent cities of Virginia, Carson City and Washington DC, with
  Baltimore and St. Louis, and with the four judicial districts of Alaska. That gives the 3068 counties in ADIF for the 48 states,
  5 in Hawaii and 4 in Alaska. A contact with an independent city may count for any county at its border. The file takes the
  first of the [county hunters' list](https://countyhunter.com/independent_cities.html); `same` in a changed copy says something else.
- `ffma.csv`: worked out from the [borders of the states](https://www2.census.gov/geo/tiger/GENZ2023/shp/cb_2023_us_state_500k.zip) of
  the US Census Bureau: all squares with land of the 48 states. Nine squares that only touch the border with Canada at 49 degrees
  north are left out. All 488 are in the [survey of the ARRL](https://www.arrl.org/files/file/FFMA/FFMA_Survey_2007.pdf) too.

The JARL has the numbers of cities and guns of Japan on its pages and does not say that others may pass them on, so they are not here.
