"""Read a Microsoft cabinet directory without unpacking its payload."""

import re
import struct


HEADER = struct.Struct("<4sIIIIIBBHHHHH")
FOLDER = struct.Struct("<IHH")
BLOCK = struct.Struct("<IHH")
ENTRY = struct.Struct("<IIHHHH")
RESERVE = 0x0004
SPANNED = 0x0003
# Cabinet members are WiX File IDs: no paths, no encodings, no '..'.
NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_.]{0,71}")
MAX_NAME = 255


class CabinetError(ValueError):
    """A cabinet whose directory cannot be trusted."""


def parse(data):
    """Return {member: (bytes, attributes)} for one complete, non-spanned cabinet.

    Only the directory is interpreted: CFFILE sizes, names, folder indices and
    offsets are checked against the CFHEADER, CFFOLDER and CFDATA structure, so
    a malformed or truncated cabinet cannot claim a member it does not carry.
    The mapping preserves the CFFILE directory order.
    """
    if type(data) is not bytes or len(data) < HEADER.size:
        raise CabinetError("truncated cabinet header")
    (signature, _, size, _, files, _, _, _, folders, count, flags, _, _) = \
        HEADER.unpack_from(data)
    if signature != b"MSCF" or size != len(data) or flags & SPANNED or not folders or not count:
        raise CabinetError("invalid cabinet header")
    position, folder_reserve, data_reserve = HEADER.size, 0, 0
    if flags & RESERVE:
        if position + 4 > len(data):
            raise CabinetError("truncated cabinet header")
        header_reserve, folder_reserve, data_reserve = struct.unpack_from("<HBB", data, position)
        position += 4 + header_reserve
    folder_rows = []
    for _ in range(folders):
        if position + FOLDER.size + folder_reserve > len(data):
            raise CabinetError("truncated cabinet folder")
        folder_rows.append(FOLDER.unpack_from(data, position))
        position += FOLDER.size + folder_reserve
    if not position <= files < len(data):
        raise CabinetError("invalid cabinet file directory")
    position, members = files, {}
    for _ in range(count):
        if position + ENTRY.size > len(data):
            raise CabinetError("truncated cabinet member record")
        member_size, offset, folder, _, _, attributes = ENTRY.unpack_from(data, position)
        position += ENTRY.size
        end = data.find(b"\0", position, position + MAX_NAME + 1)
        if end < 0:
            raise CabinetError("invalid cabinet member name")
        try:
            name = data[position:end].decode("ascii")
        except UnicodeDecodeError:
            raise CabinetError("invalid cabinet member name") from None
        position = end + 1
        if not NAME.fullmatch(name) or name in members:
            raise CabinetError("invalid cabinet member name")
        if folder >= folders:
            raise CabinetError("invalid cabinet member folder")
        members[name] = (member_size, offset, folder, attributes)
    directory_end = position
    ordered = sorted(enumerate(folder_rows), key=lambda row: row[1][0])
    starts = [row[1][0] for row in ordered]
    if any(not directory_end <= start <= len(data) for start in starts):
        raise CabinetError("invalid cabinet folder offset")
    if any(start >= following for start, following in zip(starts, starts[1:])):
        raise CabinetError("overlapping cabinet folders")
    sizes = [0] * folders
    for order, (index, (start, blocks, _)) in enumerate(ordered):
        limit = starts[order + 1] if order + 1 < len(starts) else len(data)
        offset, total = start, 0
        for _ in range(blocks):
            if offset + BLOCK.size > limit:
                raise CabinetError("truncated cabinet data block")
            _, payload, expand = BLOCK.unpack_from(data, offset)
            offset += BLOCK.size + payload + data_reserve
            if offset > limit:
                raise CabinetError("invalid cabinet data block")
            total += expand
        sizes[index] = total
    if any(offset + member_size > sizes[folder]
           for member_size, offset, folder, _ in members.values()):
        raise CabinetError("cabinet member is out of bounds")
    return {name: (member_size, attributes)
            for name, (member_size, _, _, attributes) in members.items()}
