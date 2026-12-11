# To do

check logs work correctly across user accounts

better align staging steps, currently length changes if file is selected or not,
the line grabbers also do not work, and cannot be used to drag and drop lines to re-order them

Big changes that need more detail before they can be built.

## Auto mode (big change, tbc)
Some kind of detection when units are removed and new units are added,
then run automatically.

## Power supply integration (big change, tbc)
The power supply is programmable. Best practice is for power to be off when
connecting new devices (a power spike can cause lockups).

## Labels (big change, tbc)
Each device needs a label, and labels differ by device type:
- SG301s has a big label.
- All other trackers use the same size label, but need to record the IMEI and
  the job's part code.

## DVR test logging (big change, tbc)
A way to record information from the tracker's DVR screen (`9 E O`), to
better test DVR firmware updates.
