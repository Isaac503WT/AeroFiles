# Privacy policy

AeroFiles is based on [rustyfiles](https://github.com/gelenmedya/rustyfiles) (MIT License; original copyright retained in [LICENSE](LICENSE)).

AeroFiles has no telemetry, no analytics, no crash reporting and no accounts. It does not collect, store or send any information about you, your files or how you use it.

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. The connections it can make are listed here, each with what starts it and how to turn it off.

| Connection | When | What is sent | How to turn it off |
|---|---|---|---|
| **Updates** from GitHub (`api.github.com`, `github.com`) | Every two hours, only while Settings › About › "Download updates automatically" is on, and when you press "Check for updates" | An ordinary request to `Isaac503WT/AeroFiles` releases, then the download of the new version together with `SHA256SUMS.txt` and `SHA256SUMS.txt.sig` (verified with Ed25519 starting in `v0.7.0`) | Turn "Download updates automatically" off. Portable copies do not auto-install updates |
| **Add-on and theme catalogues** from GitHub (`raw.githubusercontent.com`) | When you open Settings › Add-ons or the theme store, and when you install an item | An ordinary request for the catalogue file (`addons.json` / `themes.json`) and the selected item's download | Do not open the Add-ons / theme store page |
| **AeroCloud** (`rclone`) | Only when you configure a cloud remote and mount, upload, or back up/restore Aero Profile | Your file/profile operations directly with the cloud provider you configured | Do not configure AeroCloud remotes |
| **Weather in the Dock** from Open-Meteo (`api.open-meteo.com`, `geocoding-api.open-meteo.com`) | Only when the experimental Dock is on AND you typed a city, or turned on "Use my location" (both off by default); every 30 minutes | The city you typed, or your position rounded to about a kilometre | Leave the city empty and "Use my location" off |
| **Web search** in HyperSearch | Only when you pick "Search the web" | Your search text, to the search engine you chose, in your browser | Do not pick a web result |
| **Ferry** (files to your other computers) | Only when you turn Ferry on (off by default) | Device discovery and the files you send, on your local network only, directly between your devices | Leave Ferry off |
| **Links** (GitHub, project website) | Only when you click them | Your browser opens the page | Do not click them |

Network folders, FTP/SFTP servers and phones you open are reached because you opened them, with the credentials you gave Windows or the app.

## Third parties

When one of the connections above is used, that service's own privacy policy applies:
[GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement),
[Open-Meteo](https://open-meteo.com/en/terms#privacy), the cloud provider you configured in AeroCloud, and the search engine you chose in Settings.

## Uninstalling

AeroFiles is removed with Windows Settings › Apps › Installed apps › AeroFiles › Uninstall (or `scoop uninstall aerofiles` for the Scoop copy). Your settings stay in `%APPDATA%\AeroFiles` (or in `data\` next to the executable for the portable copy with `.aerofiles-portable`) until you delete that folder. Anything AeroFiles changed in Windows on your request (default file manager, Open / Save dialogs, the Dock) is given back when you turn it off in Settings.

Questions: open an issue at https://github.com/Isaac503WT/AeroFiles/issues.
