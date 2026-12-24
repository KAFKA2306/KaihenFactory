import json
import sys
import tempfile
import unittest
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src" / "kaihenfactory"))

import local_outfit  # noqa: E402


def asset(root, relative, guid, body=""):
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(body, encoding="utf-8")
    Path(str(path) + ".meta").write_text(f"fileFormatVersion: 2\nguid: {guid}\n", encoding="utf-8")
    return path


def ref(guid):
    return f"  m_Ref: {{fileID: 1, guid: {guid}, type: 3}}\n"


MESH, TEXTURE, UNUSED, SCRIPT, PREFAB, AVATAR = (c * 32 for c in "123456")


class LocalOutfitTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.source = Path(temp.name) / "source"
        self.unity = Path(temp.name) / "unity"
        asset(self.unity, "Packages/sdk/Script.cs", SCRIPT)
        asset(self.source, "Assets/Outfit/Models/body.fbx", MESH)
        asset(self.source, "Assets/Outfit/Textures/color.png", TEXTURE)
        asset(self.source, "Assets/Outfit/Previews/front.png", UNUSED)
        self.prefab = asset(self.source, "Assets/Outfit/Prefab/Haori.prefab", PREFAB,
                            ref(MESH) + ref(TEXTURE) + ref(SCRIPT))

    def test_import_copies_only_the_closure_and_is_repeatable(self):
        result = local_outfit.import_outfit(self.prefab, self.unity)
        self.assertEqual(result["prefab_guid"], PREFAB)
        self.assertEqual(result["written"], 6)
        self.assertTrue((self.unity / "Assets/Outfit/Textures/color.png.meta").is_file())
        self.assertFalse((self.unity / "Assets/Outfit/Previews").exists())
        self.assertEqual(local_outfit.import_outfit(self.prefab, self.unity)["written"], 0)

    def test_import_never_overwrites(self):
        target = asset(self.unity, "Assets/Outfit/Textures/color.png", TEXTURE, "owner edit")
        with self.assertRaisesRegex(ValueError, "上書きしません"):
            local_outfit.import_outfit(self.prefab, self.unity)
        self.assertEqual(target.read_text(encoding="utf-8"), "owner edit")
        self.assertFalse((self.unity / "Assets/Outfit/Prefab").exists())

    def test_import_stops_on_unresolved_reference(self):
        self.prefab.write_text(ref("9" * 32), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "参照があります"):
            local_outfit.import_outfit(self.prefab, self.unity)

    def test_request_is_private_new_and_numbered(self):
        local_outfit.import_outfit(self.prefab, self.unity)
        base_id = str(uuid.uuid4())
        requests = self.unity / ".kaihenfactory/requests"
        requests.mkdir(parents=True)
        (requests / f"{base_id}.json").write_text(json.dumps({
            "avatar_name": "Milltina + Old dress", "avatar_display_name": "Milltina", "avatar_prefab_guid": AVATAR, "avatar_product_key": "local:b1",
            "avatar_package": None, "items": [], "blueprint_id": "keep-out", "visibility": "public",
        }), encoding="utf-8")

        def reserve():
            return local_outfit.request_outfit(self.unity, "Assets/Outfit/Prefab/Haori.prefab",
                                               "羽織", "ミルティナ", like=base_id,
                                               source_character="siroino", target_character="milltina")

        first, second = reserve(), reserve()
        self.assertEqual(first["avatar_name"], "KF試験_羽織_ミルティナ_01")
        self.assertEqual(second["avatar_name"], "KF試験_羽織_ミルティナ_02")
        row = json.loads((requests / f"{first['selection_id']}.json").read_text(encoding="utf-8"))
        self.assertEqual((row["upload_mode"], row["visibility"], row["blueprint_id"]), ("new", "private", None))
        self.assertEqual(row["items"][0]["fit_mode"], "mochifitter")
        self.assertEqual(row["avatar_name"], "Milltina + 羽織")

    def test_request_on_the_body_the_outfit_was_made_for_is_native(self):
        local_outfit.import_outfit(self.prefab, self.unity)
        asset(self.unity, "Assets/Body/Body.prefab", AVATAR)

        def reserve(**kwargs):
            return local_outfit.request_outfit(self.unity, "Assets/Outfit/Prefab/Haori.prefab",
                                               "羽織", "しろいの", **kwargs)

        result = reserve(avatar_prefab="Assets/Body/Body.prefab")
        self.assertEqual(result["avatar_name"], "KF試験_羽織_しろいの_01")
        row = json.loads((self.unity / f".kaihenfactory/requests/{result['selection_id']}.json")
                         .read_text(encoding="utf-8"))
        self.assertEqual((row["fit_mode"], row["items"][0]["fit_mode"]), ("native", "native"))
        self.assertEqual((row["avatar_prefab_guid"], row["avatar_name"]), (AVATAR, "しろいの + 羽織"))
        self.assertEqual((row["upload_mode"], row["visibility"], row["blueprint_id"]), ("new", "private", None))
        with self.assertRaisesRegex(ValueError, "アバターPrefab"):
            reserve(avatar_prefab="Assets/Body/None.prefab")
        with self.assertRaisesRegex(ValueError, "両方"):
            reserve(avatar_prefab="Assets/Body/Body.prefab", source_character="siroino")
        with self.assertRaisesRegex(ValueError, "どちらか一方"):
            reserve()


if __name__ == "__main__":
    unittest.main()
