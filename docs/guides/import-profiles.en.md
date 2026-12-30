# Import and restore a BatteryHub device profile from JSON

Keep your working rule when someone shares a JSON file. **You can leave the bundled profile in place.** Opening a file sends no commands. Once applied, the profile can communicate with a matching device.

## Three checks before importing

1. Search **Device library** for the complete `VID:PID`. Match the model, receiver revision and connection. Different hardware can share an ID.
2. If you edited a personal rule, export the working JSON first. Include the model and connection in its filename so you can find it later.
3. Open **Device library → Import profile**, choose the JSON file and select **Open profile**. Check the source, interface and commands. An unfamiliar write can change device settings even if the name looks right.

![Searching for a device and reviewing personal rules](../screenshots-en/library.png)

## Decide what to do with an existing ID

- **New ID.** For a complete rule, select **Add to device library**. You can add it offline and connect the hardware later to check readings.
- **Existing ID.** Review **Changes** before replacing it. If the only difference you want is the device name, use an alias in device details. For a reading fix, compare the interface, queries and components.
- **File will not open.** Check that it contains a single JSON profile of at most 65,536 bytes. Web pages, archives and chat messages with code fences cannot be imported as rules. A new communication method may require a newer app.

## Verify and switch back

Wake the device and look for a new battery timestamp on the **Dashboard**. Check each part separately for earbuds or wireless microphones. If only an old value appears, inspect the [sample log](battery-readings.en.md).

An enabled personal rule takes priority. To return to the bundled reader, disable the matching personal rule, edit the library entry and select **Use official rule** when an official version exists. To restore your own changes, import the copy you saved earlier.

See the [custom device guide](../custom-devices.en.md) for the next steps.
