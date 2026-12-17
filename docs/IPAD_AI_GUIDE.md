# Guide an iPad user through installing Kritzel

Use the [installation guide](IPAD_INSTALLATION.md) and help the user complete one step at a time. Ask whether they are using Windows or macOS and which setup steps they have already completed. Wait for their confirmation before continuing.

The source code lives on `dev` in [Kritzel](https://github.com/DukeDuneMessiah/Kritzel). Use `Kritzel-unsigned.ipa` from a Codemagic build of that branch. The GitHub iOS workflow checks compilation and does not package an IPA. The UIKit file picker, system clipboard integration and device latency verification are still pending.

1. Help the user set up AltServer and AltStore Classic.
2. Help enable Developer Mode and trust the developer profile if required.
3. Guide the user through downloading the IPA to Files and installing it from AltStore's My Apps screen.
4. Check that Kritzel launches. Explain that a free Apple ID normally requires the app to be re-signed every seven days and that AltServer must be reachable for refreshes.
5. For updates, explain how to install a newer IPA and remind the user to back up important notebooks first.

Skip steps the user has completed. When an error occurs, ask for the exact error message and help with that step. Keep Apple ID credentials in the installation app. Consult [AltStore's documentation](https://faq.altstore.io/) for platform-specific setup and troubleshooting.
