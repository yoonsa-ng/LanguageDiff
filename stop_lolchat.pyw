"""Close the LoL chat overlay (the "Stop LoL Chat" desktop shortcut runs this). Only ends Python processes that
are running lolchat.py, never other Python programs. Ctrl+Shift+Q does the same from inside the app."""
import subprocess

PS = ("Get-CimInstance Win32_Process -Filter \"Name like 'python%'\" | "
      "Where-Object { $_.CommandLine -match '\\blolchat\\.py(\\s|\"|$)' } | "   # not this stop_lolchat.pyw
      "ForEach-Object { Stop-Process -Id $_.ProcessId -Force }")
subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", PS],
               creationflags=0x08000000)   # CREATE_NO_WINDOW
