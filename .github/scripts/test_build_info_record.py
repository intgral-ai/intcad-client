"""The build-info record reader: develop's V1 layout, one record per slice."""
import tempfile
import unittest
from pathlib import Path

import build_info_fixture as fixture
import build_info_record as reader


def expected(**changes):
    values = {"version": fixture.VERSION, "commit": fixture.COMMIT,
              "source_date_epoch": fixture.SOURCE_DATE_EPOCH,
              "account_values": fixture.PRODUCTION_ACCOUNT} | changes
    return reader.expected(**values)


class AccountDigestTests(unittest.TestCase):
    def test_digest_reproduces_develop_byte_for_byte(self):
        # develop/desktop/crates/ui-egui/tests/build_info.rs: build_stamps::account_digest.
        keys = reader.ACCOUNT_KEYS
        self.assertEqual(keys, ("INTCAD_WORKOS_PUBLIC_CLIENT_ID",
                                "INTCAD_AUTHKIT_VERIFICATION_ORIGIN",
                                "INTCAD_PRODUCT_HTTPS_ORIGIN"))
        self.assertEqual(reader.account_digest(dict(zip(keys, (
            "client_01EXAMPLE", "https://auth.example.test", "https://intcad.example.test")))),
            "sha256:9c37039da9cf89a931969ec149b4bcaac722c42de060b0780f7b443f81dab0ab")
        self.assertEqual(reader.account_digest({keys[1]: "https://auth.example.test"}),
                         "sha256:7ed67c20b371fbb3d3e6d35833f1e8e86d15f14dbf820d23bca8868976267009")
        self.assertEqual(reader.account_digest({}), "none")

    def test_production_digest_is_the_one_the_r3_binary_carried(self):
        # The R3 Windows rehearsal intcad.exe (develop #232) recorded this value.
        self.assertEqual(reader.account_digest(fixture.PRODUCTION_ACCOUNT),
                         fixture.PRODUCTION_ACCOUNT_DIGEST)

    def test_unknown_account_keys_are_refused(self):
        with self.assertRaisesRegex(reader.BuildInfoError, "account"):
            reader.account_digest(fixture.PRODUCTION_ACCOUNT | {"OTHER": "x"})


class DateTests(unittest.TestCase):
    def test_utc_date_matches_develop_build_stamps(self):
        for seconds, date in ((1_797_292_799, "2026-12-14"), (1_797_292_800, "2026-12-15"),
                              (fixture.SOURCE_DATE_EPOCH, "2026-12-15"), (315_532_800, "1980-01-01"),
                              (0, "1970-01-01"), (253_402_300_799, "9999-12-31")):
            with self.subTest(seconds=seconds):
                self.assertEqual(reader.utc_date(seconds), date)

    def test_out_of_range_or_non_integer_seconds_are_refused(self):
        for value in (-1, 253_402_300_800, True, 1.5, "1797316305"):
            with self.subTest(value=value), self.assertRaises(reader.BuildInfoError):
                reader.utc_date(value)


class ExpectedTests(unittest.TestCase):
    def test_expected_is_the_release_record(self):
        want = expected()
        self.assertEqual(want.fields(), (
            ("release", "1"), ("version", fixture.VERSION), ("commit", fixture.COMMIT),
            ("date", fixture.DATE), ("account", fixture.PRODUCTION_ACCOUNT_DIGEST)))

    def test_malformed_expectations_are_refused(self):
        for label, changes in (
            ("short commit", {"commit": fixture.COMMIT[:12]}),
            ("upper-case commit", {"commit": fixture.COMMIT.upper()}),
            ("empty version", {"version": ""}),
            ("version with NUL", {"version": "0.1.4\0"}),
            ("epoch", {"source_date_epoch": -5}),
            ("account", {"account_values": {}}),
        ):
            with self.subTest(label=label), self.assertRaises(reader.BuildInfoError):
                expected(**changes)


class ParseTests(unittest.TestCase):
    def test_develop_known_record_parses_to_its_fields(self):
        # The exact bytes develop's known_inputs_give_the_exact_record test pins.
        raw = (b"INTCAD_BUILD_INFO_V1\0release=1\0version=0.1.4\0commit=4f0c2b7d9e1a3c5b6d8e0f1a2b3c4d5e6f708192"
               b"\0date=2026-12-14\0account=none\0\x1e")
        fields, end = reader.parse_record(raw, 0, len(raw))
        self.assertEqual(fields, (("release", "1"), ("version", "0.1.4"),
                                  ("commit", "4f0c2b7d9e1a3c5b6d8e0f1a2b3c4d5e6f708192"),
                                  ("date", "2026-12-14"), ("account", "none")))
        self.assertEqual(end, len(raw))

    def test_malformed_records_are_refused(self):
        good = (("release", "1"), ("version", fixture.VERSION), ("commit", fixture.COMMIT),
                ("date", fixture.DATE), ("account", fixture.PRODUCTION_ACCOUNT_DIGEST))
        cases = {
            "truncated": fixture.record()[:-2],
            "no NUL before RS": fixture.record(end=b"\x1e"),
            "missing field": fixture.record(fields=good[:2]),
            "extra field": fixture.record(fields=(*good, ("extra", "1"))),
            "fields out of order": fixture.record(fields=(good[1], good[0], *good[2:])),
            "field without =": fixture.record(fields=good).replace(b"date=", b"date"),
            "non-ASCII value": fixture.record(version="0.1.4é"),
            "control byte value": fixture.record(version="0.1.4\x07"),
        }
        for label, raw in cases.items():
            with self.subTest(label=label), self.assertRaises(reader.BuildInfoError):
                reader.parse_record(raw, 0, len(raw))

    def test_an_unbounded_record_is_refused(self):
        raw = fixture.record(version="9" * (reader.MAX_RECORD_BYTES + 1))
        with self.assertRaisesRegex(reader.BuildInfoError, "truncated|bound"):
            reader.parse_record(raw, 0, len(raw))


class CheckTests(unittest.TestCase):
    def check(self, data, kind, want=None):
        return reader.check(data, kind, expected() if want is None else want)

    def test_one_record_per_single_architecture_image(self):
        for kind, image in (("elf", fixture.elf(fixture.record())),
                            ("pe", fixture.pe(fixture.record())),
                            ("macho", fixture.macho(fixture.record()))):
            with self.subTest(kind=kind):
                facts = self.check(image, kind)
                self.assertEqual(len(facts), 1)
                self.assertEqual(facts[0]["offset"], image.index(b"INTCAD_BUILD_INFO_V1\0"))
                self.assertEqual(dict(facts[0]["fields"]), dict(expected().fields()))

    def test_the_r3_rehearsal_record_passes_with_the_production_account(self):
        raw = (b"INTCAD_BUILD_INFO_V1\0release=1\0version=0.1.4\0commit=8d701baa23adb15c493980ba419121341726355a"
               b"\0date=2026-12-15\0account=sha256:8d9ada33e83c384e253471c4d3fe94f429a8feccdc4ff36e34590c4176f9ef69"
               b"\0\x1e")
        self.assertEqual(raw, fixture.record())
        self.assertEqual(len(self.check(fixture.pe(raw), "pe")), 1)

    def test_a_missing_record_is_refused(self):
        for kind, image in (("elf", fixture.elf()), ("pe", fixture.pe()), ("macho", fixture.macho())):
            with self.subTest(kind=kind), self.assertRaisesRegex(reader.BuildInfoError, "no build-info record"):
                self.check(image, kind)

    def test_two_records_in_one_slice_are_refused(self):
        for kind, image in (("elf", fixture.elf(fixture.record(), fixture.record())),
                            ("pe", fixture.pe(fixture.record() + b"pad" + fixture.record())),
                            ("macho", fixture.macho(fixture.record(), fixture.record()))):
            with self.subTest(kind=kind), self.assertRaisesRegex(reader.BuildInfoError, "2 build-info records"):
                self.check(image, kind)

    def test_each_field_must_match(self):
        for field, record in (
            ("release", fixture.record(release="0")),
            ("version", fixture.record(version="0.1.3")),
            ("version", fixture.record(version="")),
            ("commit", fixture.record(commit="")),
            ("commit", fixture.record(commit="0" * 40)),
            ("date", fixture.record(date="2026-12-16")),
            ("account", fixture.record(account="none")),
            ("account", fixture.record(account="sha256:" + "0" * 64)),
        ):
            with self.subTest(field=field, record=record), \
                    self.assertRaisesRegex(reader.BuildInfoError, f"field {field}"):
                self.check(fixture.elf(record), "elf")

    def test_a_truncated_record_at_the_end_of_the_image_is_refused(self):
        image = fixture.elf(filler=b"") + fixture.record()[:-1]
        with self.assertRaisesRegex(reader.BuildInfoError, "truncated"):
            self.check(image, "elf")

    def test_the_image_must_be_the_expected_format(self):
        for kind, image in (("elf", fixture.pe(fixture.record())),
                            ("pe", fixture.elf(fixture.record())),
                            ("pe", b"MZ" + fixture.record()),
                            ("macho", fixture.elf(fixture.record())),
                            ("elf", b""),
                            ("zip", fixture.elf(fixture.record()))):
            with self.subTest(kind=kind, head=image[:4]), self.assertRaises(reader.BuildInfoError):
                self.check(image, kind)


class FatMachOTests(unittest.TestCase):
    def check(self, data, want=None):
        return reader.check(data, "macho", expected() if want is None else want)

    def test_each_slice_of_a_universal_binary_has_its_own_record(self):
        for magic64 in (False, True):
            with self.subTest(magic64=magic64):
                image = fixture.fat((fixture.CPU_X86_64, fixture.macho(fixture.record(), cputype=fixture.CPU_X86_64)),
                                    (fixture.CPU_ARM64, fixture.macho(fixture.record())), magic64=magic64)
                facts = self.check(image)
                self.assertEqual([fact["slice"] for fact in facts], ["x86_64", "arm64"])
                self.assertEqual(len({fact["offset"] for fact in facts}), 2)

    def test_a_slice_without_a_record_is_refused(self):
        image = fixture.fat((fixture.CPU_X86_64, fixture.macho(cputype=fixture.CPU_X86_64)),
                            (fixture.CPU_ARM64, fixture.macho(fixture.record())))
        with self.assertRaisesRegex(reader.BuildInfoError, "x86_64.*no build-info record"):
            self.check(image)

    def test_two_records_in_one_slice_of_a_universal_binary_are_refused(self):
        image = fixture.fat((fixture.CPU_X86_64, fixture.macho(fixture.record(), cputype=fixture.CPU_X86_64)),
                            (fixture.CPU_ARM64, fixture.macho(fixture.record(), fixture.record())))
        with self.assertRaisesRegex(reader.BuildInfoError, "arm64.*2 build-info records"):
            self.check(image)

    def test_a_wrong_field_in_one_slice_is_refused(self):
        image = fixture.fat((fixture.CPU_X86_64, fixture.macho(fixture.record(), cputype=fixture.CPU_X86_64)),
                            (fixture.CPU_ARM64, fixture.macho(fixture.record(release="0"))))
        with self.assertRaisesRegex(reader.BuildInfoError, "arm64.*field release"):
            self.check(image)

    def test_a_record_outside_every_slice_is_refused(self):
        image = fixture.fat((fixture.CPU_ARM64, fixture.macho(fixture.record())), gap=fixture.record())
        with self.assertRaisesRegex(reader.BuildInfoError, "outside"):
            self.check(image)

    def test_truncated_universal_macho_headers_are_refused_not_struct_errors(self):
        for magic in (b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"):
            for length in range(4, 8):
                with self.subTest(magic=magic, length=length), \
                        self.assertRaisesRegex(reader.BuildInfoError,
                                               "truncated|Mach-O"):
                    reader.slices(magic + bytes(length - 4), "macho")

    def test_truncated_thin_macho_headers_are_refused(self):
        for magic, minimum in ((b"\xcf\xfa\xed\xfe", 32),
                               (b"\xfe\xed\xfa\xcf", 32),
                               (b"\xce\xfa\xed\xfe", 28),
                               (b"\xfe\xed\xfa\xce", 28)):
            for length in (4, minimum - 1):
                with self.subTest(magic=magic, length=length), \
                        self.assertRaisesRegex(reader.BuildInfoError,
                                               "not a Mach-O image"):
                    reader.slices(magic + bytes(max(0, length - 4)), "macho")

    def test_malformed_universal_headers_are_refused(self):
        good = fixture.fat((fixture.CPU_ARM64, fixture.macho(fixture.record())))
        mismatched = fixture.fat((fixture.CPU_X86_64, fixture.macho(fixture.record())))
        duplicate = fixture.fat((fixture.CPU_ARM64, fixture.macho(fixture.record())),
                                (fixture.CPU_ARM64, fixture.macho(fixture.record())))
        cases = {
            "no slices": good[:4] + bytes(4) + good[8:],
            "slice beyond the end": good[:good.index(fixture.MH_MAGIC_64)] + fixture.MH_MAGIC_64,
            "slice that is not Mach-O": good.replace(fixture.MH_MAGIC_64, b"\0\0\0\0"),
            "slice CPU differs from its header": mismatched,
            "duplicate architecture": duplicate,
            "too many slices": good[:4] + (1000).to_bytes(4, "big") + good[8:],
        }
        for label, image in cases.items():
            with self.subTest(label=label), self.assertRaises(reader.BuildInfoError):
                self.check(image)


class FileTests(unittest.TestCase):
    def test_check_file_reads_the_file_bytes(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "intcad"
            path.write_bytes(fixture.elf(fixture.record()))
            facts = reader.check_file(path, "elf", expected())
            self.assertEqual(len(facts), 1)
            path.write_bytes(fixture.elf(fixture.record(release="0")))
            with self.assertRaisesRegex(reader.BuildInfoError, "field release"):
                reader.check_file(path, "elf", expected())
            path.write_bytes(b"")
            with self.assertRaises(reader.BuildInfoError):
                reader.check_file(path, "elf", expected())


if __name__ == "__main__":
    unittest.main()
