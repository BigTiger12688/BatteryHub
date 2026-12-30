# Why battery readings differ from the manufacturer’s app

If your mouse shows 65% while the vendor app shows 91%, note the time, connection and charging state in both apps. Yesterday’s wireless sample and a new reading taken just after connecting a cable cannot settle the discrepancy.

## Trace a single reading

Right-click the device card on the **Dashboard** and open **Battery analysis → Sample log**. For a device with several batteries, select the same component in both apps. Find a fresh sample close to the comparison time.

| Field | What to look for |
| --- | --- |
| Raw level | What the device supplied. A coarse level gives you no exact percentage to compare. |
| Voltage calibration | An estimate based on a matching curve and a valid voltage. Check whether the cable was connected. |
| Displayed | Compare this with the card to see which reading was used. |

![Raw readings and calibration in Battery analysis](../screenshots-en/analysis.png)

Even if the calibrated result and vendor app both say 91%, they may use similar voltage curves. Agreement at one point tells you little about the rest of the range. Compare several different levels during normal use.

## Why the number can rise after sleep

Voltage can rebound as the device rests. Compare three samples taken before sleep, after waking and a few minutes into normal use. A higher voltage with the same charging state can lift an estimate. If the raw percentage rose too, the device changed its own report. On devices without a charging flag, the percentage alone cannot establish whether charging occurred.

## History exists but runtime is missing

Check the observation period, valid drops and prediction error under **Battery analysis**. Identical samples throughout a day draw a flat line without telling you how long a 1% drop takes. Charge when convenient. There is no need to run the battery down to shutdown. If you usually recharge at 30%, check the learned rates within the ranges you actually use.

See the [battery FAQ](../faq.en.md) for more cases.
