# Install Kritzel on an iPad

The iPad build is experimental. Its source lives on `dev` in [Kritzel](https://github.com/DukeDuneMessiah/Kritzel). Build the unsigned IPA from that branch using `codemagic.yaml`; the GitHub iOS workflow checks compilation only. File import/export through a UIKit picker, system clipboard integration and device latency verification are still pending.

## Set up AltStore Classic

1. Download and install [AltServer](https://altstore.io/) on Windows or macOS. On Windows, follow AltStore's instructions for iTunes and iCloud.
2. Connect the iPad by USB. In AltServer, choose **Install AltStore** and select the iPad, then sign in with your Apple ID.
3. On the iPad, trust the developer profile and enable Developer Mode if prompted.

## Install the test build

1. Download `Kritzel-unsigned.ipa` from the Codemagic build artifacts for `dev` and save it in Files.
2. Open **AltStore Classic**, go to **My Apps**, tap **+** and select the IPA. AltStore signs and installs the app.
3. Open Kritzel from the Home Screen.

## Refresh and update

With a free Apple ID, apps normally need to be re-signed every seven days. Keep AltServer reachable so AltStore can refresh the signature.

To update, back up important notebooks and install the new IPA over the existing app. Notebook retention across test-build updates still needs verification.

See [AltStore Help](https://faq.altstore.io/) for troubleshooting.
