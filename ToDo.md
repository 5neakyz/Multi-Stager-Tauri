# To do (NOT NOT DO ANYTHING UNLESS EXPLICITLY ASKED FROM HERE)

change default theme to vs code style

check logs work correctly across user accounts
check log overflow behaviour

impove auto stage - to better detect units - see logs

after reseting bluetooth name -> return to default show screen (prod screen) whatever is selected in staging options
test all after staging tick boxes

add IFS screen - auto big card screen

# Big changes that need more detail before they can be built.

## Power supply integration (big change, tbc)
The power supply is programmable. Best practice is for power to be off when
connecting new devices (a power spike can cause lockups).

## Labels (big change, tbc)
Each device needs a label, and labels differ by device type:
- SG301s has a big label.
- All other trackers use the same size label, but need to record the IMEI and
  the job's part code.

## DVR test logging (done: DVR monitor, see `docs/plans/dvr-monitor.md`)
A way to record information from the tracker's DVR screen (`9 e o`), to
better test DVR firmware updates.

io board integration   