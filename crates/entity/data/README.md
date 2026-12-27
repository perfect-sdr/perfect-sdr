# Country file

`cty.csv` is the "Big CTY" country file by Jim Reisert, AD1C, from <https://www.country-files.com>, of 24 December 2026, unchanged
except for the ends of the lines. To renew it, load <https://www.country-files.com/bigcty/cty.csv>. People can also load a
newer one in the app.

It comes with this [license](https://www.country-files.com/copyright/):

> Copyright © 1994-2026 Jim Reisert, AD1C
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation
> files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy,
> modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
> Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
> WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
> COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
> ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

The lists of islands, parks and summits are not here, because their owners do not allow that or do not say so. The app loads them for
one person when that person asks for it.

## Deleted countries and first days

`deleted.csv` has the 62 entities that ARRL took off the DXCC list, with their numbers, zones and days, from ARRL's list
<https://www.arrl.org/files/file/DXCC/2019_DXCC_Deleted_June.pdf>. `starts.csv` has the first days of current entities that were added
later than the list itself, from <https://www.arrl.org/files/file/DXCC/DXCC_Current.pdf> of January 2026. Both were written by hand from
the facts in these documents. Places are rounded to whole degrees and are ours. The list has a "February 29, 1994" for Penguin
Islands, a day that did not exist; the last day of that month is used. The country file has no deleted entities.

## Lists of users and members

None of these is in the repository. The app loads each one for one person when that person asks for it, and keeps only callsigns, days
and member numbers. Requests say from which day the copy is, so that an unchanged list is not sent again.

| List | From | By itself |
| --- | --- | --- |
| LoTW users | <https://lotw.arrl.org/lotw-user-activity.csv>, offered to developers by ARRL and renewed about once a week | weekly, if switched on |
| eQSL, Authenticity Guaranteed | <https://www.eqsl.cc/qslcard/DownloadedFiles/AGMemberlist.txt> | weekly, if switched on |
| SKCC members | <https://www.skccgroup.com/membership_data/skccdata.txt>, free to download by the privacy policy of the club | weekly, if switched on |
| Club Log users and most wanted | <https://clublog.org/api/v1/>, with a token of the person; Club Log does not want this on a timer | never |
| FISTS members | <https://www.g4bki.com/call_history/fists.txt>, supplied freely for public use by its owner. The club itself has no public list | never |
