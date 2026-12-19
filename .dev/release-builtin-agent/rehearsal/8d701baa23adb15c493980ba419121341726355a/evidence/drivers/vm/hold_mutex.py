"""R3: hold Windows Installer's Global\\_MSIExecute mutex for N seconds, so any msiexec started
meanwhile finds another installation in progress (ERROR_INSTALL_ALREADY_RUNNING, 1618).
Needs an elevated token (creating a Global\\ object). Run: python -B hold_mutex.py SECONDS STATUS
"""
import ctypes
import json
import sys
import time

kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
kernel32.CreateMutexW.restype = ctypes.c_void_p
handle = kernel32.CreateMutexW(None, True, "Global\\_MSIExecute")
status = {"handle": bool(handle), "lastError": ctypes.get_last_error(), "since": time.time()}
with open(sys.argv[2], "w") as out:
    json.dump(status, out)
time.sleep(int(sys.argv[1]))
kernel32.ReleaseMutex(ctypes.c_void_p(handle))
kernel32.CloseHandle(ctypes.c_void_p(handle))
