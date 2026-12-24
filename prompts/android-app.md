build an android app that syncs the clipboard with this.

- the app should be a keyboard app called keyboard plus
- app will be simple, memory efficient with basic keyboard features (see screenshots in prompts/ss)
- features im interested in rn:
  - arrow keys to move the cursor
  - numbers row
  - predictions
  - clipboard
  - emojis
  - settings for typing, layout & keys and emojis
  - support for various languages specially english and urdu. And a top 5-10 mostly spoken ones if not all
- move the code for the desktop app to a new directory called 'windows' and create a new one for 'android'
- for syncing clipboards, the windows app should show a qr-code (build a unique string for each device and generate qr code for that). The android app should scan the code and join the sync chain.
- I want device-to-device private communication. No server.
- when the user copies anything on any device, the entries are updated in both
