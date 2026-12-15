"""Read only the fixed Windows Installer tables needed for release verification."""

import ctypes
from ctypes import wintypes
import re

from make_linux_tarball import Refused, _require


TABLES = {
    "Upgrade": ("UpgradeCode", "VersionMin", "VersionMax", "Attributes", "ActionProperty"),
    "AppSearch": ("Property", "Signature_"),
    "RegLocator": ("Signature_", "Root", "Key", "Name", "Type"),
    "InstallExecuteSequence": ("Action", "Condition", "Sequence"),
    "Feature": ("Feature", "Level"),
    "FeatureComponents": ("Feature_", "Component_"),
    "File": ("File", "Component_", "FileSize", "Sequence", "Attributes"),
    "Media": ("DiskId", "LastSequence", "Cabinet"),
}
STREAM = re.compile(r"[A-Za-z0-9_.-]{1,64}")
WORD_COUNT = 15
SUMMARY_COMPRESSED = 0x0002


def _library():
    """Bind the read-only Windows Installer calls used by this module."""
    try:
        api = ctypes.WinDLL("msi.dll", winmode=0x800)  # LOAD_LIBRARY_SEARCH_SYSTEM32
    except (AttributeError, OSError) as error:
        raise Refused("Windows Installer read-only database API unavailable") from error
    handle = wintypes.UINT
    pointer = ctypes.POINTER(handle)
    for name, arguments in {
        "MsiOpenDatabaseW": (wintypes.LPCWSTR, ctypes.c_void_p, pointer),
        "MsiDatabaseOpenViewW": (handle, wintypes.LPCWSTR, pointer),
        "MsiViewExecute": (handle, handle),
        "MsiViewFetch": (handle, pointer),
        "MsiRecordGetStringW": (handle, wintypes.UINT, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)),
        "MsiRecordReadStream": (handle, wintypes.UINT, wintypes.LPSTR, ctypes.POINTER(wintypes.DWORD)),
        "MsiGetSummaryInformationW": (handle, wintypes.LPCWSTR, wintypes.UINT, pointer),
        "MsiSummaryInfoGetPropertyW": (
            handle, wintypes.UINT, ctypes.POINTER(wintypes.UINT), ctypes.POINTER(ctypes.c_int),
            ctypes.POINTER(wintypes.FILETIME), wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)),
        "MsiCloseHandle": (handle,),
    }.items():
        function = getattr(api, name)
        function.argtypes, function.restype = arguments, wintypes.UINT
    return api


def read_tables(path):
    """Open the package database read-only; do not invoke Windows Installer."""
    api = _library()
    handle = wintypes.UINT
    database = handle()
    _require(api.MsiOpenDatabaseW(str(path), None, ctypes.byref(database)) == 0,
             "cannot open MSI database read-only")
    results = {}
    try:
        for table, columns in TABLES.items():
            query = "SELECT " + ", ".join(f"`{column}`" for column in columns) + f" FROM `{table}`"
            view = handle()
            _require(api.MsiDatabaseOpenViewW(database, query, ctypes.byref(view)) == 0,
                     f"required MSI table unavailable: {table}")
            try:
                _require(api.MsiViewExecute(view, 0) == 0, f"cannot read MSI table: {table}")
                rows = []
                for _ in range(50_001):
                    record = handle()
                    status = api.MsiViewFetch(view, ctypes.byref(record))
                    if status == 259:  # ERROR_NO_MORE_ITEMS
                        break
                    _require(status == 0 and len(rows) < 50_000, f"invalid MSI rows: {table}")
                    try:
                        row = []
                        for index in range(1, len(columns) + 1):
                            text = ctypes.create_unicode_buffer(4096)
                            size = wintypes.DWORD(len(text))
                            _require(api.MsiRecordGetStringW(record, index, text, ctypes.byref(size)) == 0,
                                     f"invalid MSI column value: {table}")
                            row.append(text.value)
                        rows.append(tuple(row))
                    finally:
                        api.MsiCloseHandle(record)
                results[table] = rows
            finally:
                api.MsiCloseHandle(view)
    finally:
        api.MsiCloseHandle(database)
    return results


def read_summary_word_count(path):
    """Read the package Word Count (PID 15) through the read-only API."""
    api = _library()
    handle = wintypes.UINT
    database = handle()
    _require(api.MsiOpenDatabaseW(str(path), None, ctypes.byref(database)) == 0,
             "cannot open MSI database read-only")
    try:
        summary = handle()
        _require(api.MsiGetSummaryInformationW(database, None, 0, ctypes.byref(summary)) == 0,
                 "cannot open MSI summary information")
        try:
            kind, value = wintypes.UINT(), ctypes.c_int()
            stamp, text = wintypes.FILETIME(), ctypes.create_unicode_buffer(64)
            length = wintypes.DWORD(64)
            _require(api.MsiSummaryInfoGetPropertyW(
                summary, WORD_COUNT, ctypes.byref(kind), ctypes.byref(value), ctypes.byref(stamp),
                text, ctypes.byref(length)) == 0 and kind.value in (2, 3),
                "cannot read MSI summary word count")
            return value.value
        finally:
            api.MsiCloseHandle(summary)
    finally:
        api.MsiCloseHandle(database)


def read_stream(path, name, limit):
    """Read one named embedded stream from the package database, read-only."""
    _require(type(name) is str and STREAM.fullmatch(name) is not None,
             "invalid MSI stream name")
    _require(type(limit) is int and limit > 0, "invalid MSI stream byte limit")
    api = _library()
    handle = wintypes.UINT
    database = handle()
    _require(api.MsiOpenDatabaseW(str(path), None, ctypes.byref(database)) == 0,
             "cannot open MSI database read-only")
    try:
        view = handle()
        query = f"SELECT `Data` FROM `_Streams` WHERE `Name` = '{name}'"
        _require(api.MsiDatabaseOpenViewW(database, query, ctypes.byref(view)) == 0,
                 "cannot read MSI stream")
        try:
            _require(api.MsiViewExecute(view, 0) == 0, "cannot read MSI stream")
            record = handle()
            _require(api.MsiViewFetch(view, ctypes.byref(record)) == 0, "missing MSI stream")
            try:
                return _read_stream(api, record, limit)
            finally:
                api.MsiCloseHandle(record)
        finally:
            api.MsiCloseHandle(view)
    finally:
        api.MsiCloseHandle(database)


def _read_stream(api, record, limit):
    """Copy one binary record field in bounded chunks until it ends."""
    buffer = ctypes.create_string_buffer(1024 * 1024)
    chunks, size = [], 0
    while True:
        count = wintypes.DWORD(len(buffer))
        _require(api.MsiRecordReadStream(record, 1, buffer, ctypes.byref(count)) == 0,
                 "cannot read MSI stream")
        if count.value == 0:
            return b"".join(chunks)
        size += count.value
        _require(size <= limit, "MSI stream exceeds its byte limit")
        chunks.append(buffer.raw[:count.value])
