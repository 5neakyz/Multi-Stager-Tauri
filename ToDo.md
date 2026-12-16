# To do (NOT NOT DO ANYTHING UNLESS EXPLICITLY ASKED FROM HERE)

change default theme to vs code style

check logs work correctly across user accounts
check log overflow behaviour

impove auto stage - to better detect units - see logs

after reseting bluetooth name -> return to default show screen (prod screen) whatever is selected in staging options
test all after staging tick boxes


loggs record fw version , bt name, num stats, stage result, stage time

logging saved to network drive so accessible via many people - but needs to work if network drive down, 
loggs should be archived or migrated to network drive if possible - do not want to be constantly reading to network drive after every single unit is staged- needs to be batched somehow

stagers should support opening these logs searching and viewing easily

add log behavior to help info


# Big changes that need more detail before they can be built.

## logs
loggs record fw version , bt name, num stats, stage result, stage time
logging saved to network drive so accessible via many people - but needs to work if network drive down, 
loggs should be archived or migrated to network drive if possible - do not want to be constantly reading to network drive after every single unit is staged- needs to be batched somehow
stagers should support opening these logs searching and viewing easily
add log behavior to help info

## Power supply integration (big change, tbc)
The power supply is programmable. Best practice is for power to be off when
connecting new devices (a power spike can cause lockups).

## Labels (big change, tbc)
Each device needs a label, and labels differ by device type:
- SG301s has a big label.
- All other trackers use the same size label, but need to record the IMEI and
  the job's part code.

## ~~DVR test logging~~ (done: DVR monitor, see `docs/plans/dvr-monitor.md`)
A way to record information from the tracker's DVR screen (`9 e o`), to
better test DVR firmware updates.

show power in DVR screen
include storage 
integrat prod test (no cams)

lete update firmware 
let me commission or decomm

io board integration 
improve DVR record keeping (CSV has duplicates)