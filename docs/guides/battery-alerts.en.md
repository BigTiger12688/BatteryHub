# Set per-device low-battery alerts and charging targets

If you prefer to charge the mouse at 25% but rarely worry about the keyboard until it reaches 10%, set shared thresholds first. Override only the devices that need different treatment.

## Give three devices different alerts

1. In **Settings → Low battery alert**, set three thresholds in descending order. For example, keep 20%, 10% and 5% and leave the keyboard on **Use defaults**.
2. On the **Dashboard**, open the mouse card and choose **Custom** under **Low battery alert**. Set the first level to 25%, keep the other two below it and save.
3. Choose **Mute** for an unused spare. To bring its alerts back later, switch the device to **Use defaults**.

![Low-battery thresholds and a sample desktop notification](../screenshots-en/levels.png)

## Notify me at 80% charge

Open the device card, set **Charge target alert** to 80 and save. Enter `0` to disable it. This sends a notification based on the reported level. It cannot stop charging. A laptop at its manufacturer’s charge limit may still have external power while Windows reports that charging has stopped.

## Test the notification before the battery runs down

Select a level in the low-battery settings and click the monitor icon to send a test. To keep alerts in Windows Notification Center, turn on **Use Windows notifications** under **Settings → Monitoring and alerts**. A test checks the notification itself. A real alert also needs a valid battery reading.

While Game mode is active, desktop pop-ups pause. For controller warnings during play, set up the [low-battery strip](game-overlay.en.md), include the controller in the trigger list and check that it is unmuted.
