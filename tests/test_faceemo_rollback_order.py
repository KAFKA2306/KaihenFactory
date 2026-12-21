"""Regression tests for Item 236 rollback cleanup ordering.

Unity logs `Nested Prefab problem. Missing Nested Prefab Asset: FaceEmoPrefab`
when a failed run rolls back created assets by deleting the generated
FaceEmoPrefab folder before the saved Variant that references it. The Variant
is reimported against the already-deleted nested prefab. The shipped pure C#
helper (`unity/Editor/KaihenAssetRollback.cs`) supplies dependency-safe
deletion order, and these tests also build a synthetic rurune-like Prefab
Variant fixture to verify nested reference integrity across the cleanup.
"""
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "unity" / "Editor" / "KaihenAssetRollback.cs"
BATCH = ROOT / "unity" / "Editor" / "Batch.cs"

PROGRAM_CS = """using System;
using System.Collections.Generic;
using KaihenFactory;

public static class Program {
    public static int Main(string[] args) {
        var order = KaihenAssetRollback.DeletionOrder(new List<string>(args));
        foreach (var path in order) Console.WriteLine(path);
        return 0;
    }
}
"""


def build_harness(workdir: Path) -> Path:
    dotnet = shutil.which("dotnet")
    if not dotnet:
        raise unittest.SkipTest("dotnet SDK is required to compile KaihenAssetRollback.cs")
    workdir.mkdir(parents=True, exist_ok=True)
    version = subprocess.run(
        [dotnet, "--version"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60
    )
    if version.returncode != 0:
        raise AssertionError("dotnet --version failed: " + version.stderr)
    major = int(version.stdout.strip().split(".")[0])
    tfm = f"net{major}.0"
    (workdir / "harness.csproj").write_text(
        f"""<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>{tfm}</TargetFramework>
    <ImplicitUsings>disable</ImplicitUsings>
    <Nullable>disable</Nullable>
    <LangVersion>9.0</LangVersion>
    <AssemblyName>harness</AssemblyName>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="{SOURCE.as_posix()}" Link="KaihenAssetRollback.cs" />
  </ItemGroup>
</Project>
""",
        encoding="utf-8",
    )
    (workdir / "Program.cs").write_text(PROGRAM_CS, encoding="utf-8")
    build = subprocess.run(
        [dotnet, "build", str(workdir / "harness.csproj"), "-c", "Release", "--nologo", "-v:q"],
        cwd=workdir,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=240,
    )
    if build.returncode != 0:
        raise AssertionError("C# harness build failed:\n" + build.stdout + "\n" + build.stderr)
    matches = sorted((workdir / "bin").rglob("harness.exe"))
    if not matches:
        raise AssertionError("harness.exe not produced")
    return matches[0]


class AssetRollbackOrderTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.work = Path(cls._tmp.name)
        cls.harness = build_harness(cls.work / "harness")

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def order(self, *paths):
        proc = subprocess.run(
            [str(self.harness), *paths],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=60,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        return [line for line in proc.stdout.splitlines() if line]

    def test_rollback_deletes_variant_before_its_nested_and_project_dependencies(self):
        project_folder = "Assets/KaihenFactory/FaceEmo/22222222-2222-2222-2222-222222222222"
        generated_dir = "Assets/Suzuryg/FaceEmo/Generated/20261219_000000"
        prefab_folder = "Assets/Suzuryg/FaceEmo/Prefabs/RuruneLike_abcdef0123456789"
        output = "Assets/KaihenFactory/Prefabs/22222222-2222-2222-2222-222222222222.prefab"
        material = "Assets/KaihenFactory/Materials/22222222_Extracted.mat"
        created_assets = [material, generated_dir, prefab_folder, project_folder, output]
        self.assertEqual(
            self.order(*created_assets),
            [output, project_folder, prefab_folder, generated_dir, material],
        )

    def test_rollback_order_dedupes_paths_and_ignores_blanks(self):
        self.assertEqual(
            self.order(
                "Assets/Project/",
                "",
                "Assets\\Project",
                "Assets/Prefabs/Out.prefab",
                "Assets/Suzuryg/FaceEmo/Prefabs/Run/FaceEmoPrefab.prefab",
            ),
            [
                "Assets/Suzuryg/FaceEmo/Prefabs/Run/FaceEmoPrefab.prefab",
                "Assets/Prefabs/Out.prefab",
                "Assets\\Project",
            ],
        )

    def test_imported_faceemo_assets_are_rolled_back_after_dependents_in_child_before_parent_order(self):
        imported_parent = "Assets/Suzuryg/FaceEmo/Imported"
        imported_dir = "Assets/Suzuryg/FaceEmo/Imported/20261221_120000"
        generated_dir = "Assets/Suzuryg/FaceEmo/Generated/20261221_120000"
        prefab_folder = "Assets/Suzuryg/FaceEmo/Prefabs/RuruneLike_abcdef0123456789"
        project_folder = "Assets/KaihenFactory/FaceEmo/22222222-2222-2222-2222-222222222222"
        output = "Assets/KaihenFactory/Prefabs/22222222-2222-2222-2222-222222222222.prefab"
        # EnsureFaceEmoSetup records the imported parent/child before generation,
        # moves the project folder after the generated prefab folder, and Batch
        # records the saved Variant last.
        created_assets = [
            imported_parent,
            imported_dir,
            generated_dir,
            prefab_folder,
            project_folder,
            output,
        ]
        order = self.order(*created_assets)
        self.assertEqual(
            order,
            [output, project_folder, prefab_folder, generated_dir, imported_dir, imported_parent],
        )
        self.assertLess(order.index(imported_dir), order.index(imported_parent))

        batch = BATCH.read_text(encoding="utf-8")
        import_fn = batch[batch.index("static FaceEmoImportOutcome ImportFaceEmoSourceFx"):]
        import_fn = import_fn[:import_fn.index("static FaceEmoSetupResult EnsureFaceEmoSetup")]
        parent_add = import_fn.index("createdAssets.Add(importedParent);")
        child_add = import_fn.index("createdAssets.Add(importedDir);")
        ctor = import_fn.index("importerConstructor.Invoke(")
        self.assertLess(parent_add, child_add)
        self.assertLess(child_add, ctor)
        self.assertIn("WaitForUniqueFaceEmoImportedSlot", import_fn)
        self.assertIn("PruneMissingImportedTracking", import_fn)
        self.assertIn("createdAssets.Remove(tracked);", import_fn)
        self.assertNotIn("createdAssets.Add(importedDir);", batch[:batch.index("static FaceEmoImportOutcome ImportFaceEmoSourceFx")])

    def test_batch_uses_dependency_safe_rollback_for_both_cleanup_paths(self):
        batch = BATCH.read_text(encoding="utf-8")
        helper = SOURCE.read_text(encoding="utf-8")
        self.assertEqual(batch.count("RollbackCreatedAssets(createdAssets);"), 2)
        self.assertNotIn("foreach (var assetPath in createdAssets) AssetDatabase.DeleteAsset(assetPath);", batch)
        self.assertIn("KaihenAssetRollback.DeletionOrder(createdAssets)", batch)
        self.assertIn("AssetDatabase.DeleteAsset(assetPath)", batch)
        project_add = batch.index("createdAssets.Add(projectFolder);")
        project_move = batch.index("createdAssets.Remove(projectFolder);")
        self.assertLess(project_add, project_move)
        self.assertLess(project_move, batch.index("createdAssets.Add(output);"))
        self.assertNotIn("using UnityEngine", helper)
        self.assertNotIn("using UnityEditor", helper)


GUID = lambda c: c * 32  # noqa: E731


MODEL_GUID = GUID("a")
BASE_GUID = GUID("b")
NESTED1_GUID = GUID("c")
NESTED2_GUID = GUID("d")
NESTED3_GUID = GUID("e")
FACEEMO_GUID = GUID("f")
CHILD1_GUID = GUID("1")
CHILD2_GUID = GUID("2")
PROJECT_GUID = GUID("3")
FX_GUID = GUID("4")
OUTPUT_GUID = GUID("5")
MATERIAL_GUID = GUID("6")

BASE_PATH = "Assets/Avatar/RuruneLike/Prefab/FaceTracking/RuruneLike F.prefab"
MODEL_PATH = "Assets/Avatar/RuruneLike/FBX/RuruneLike.fbx"
FACEEMO_FOLDER = "Assets/Suzuryg/FaceEmo/Prefabs/RuruneLike_abcdef0123456789"
FACEEMO_PATH = FACEEMO_FOLDER + "/FaceEmoPrefab.prefab"
GENERATED_DIR = "Assets/Suzuryg/FaceEmo/Generated/20261219_000000"
FX_PATH = GENERATED_DIR + "/FaceEmo_FX.controller"
PROJECT_FOLDER = "Assets/KaihenFactory/FaceEmo/22222222-2222-2222-2222-222222222222"
PROJECT_PATH = PROJECT_FOLDER + "/FaceEmoProject.asset"
OUTPUT_PATH = "Assets/KaihenFactory/Prefabs/22222222-2222-2222-2222-222222222222.prefab"
MATERIAL_PATH = "Assets/KaihenFactory/Materials/22222222_Extracted.mat"


def prefab_instance(doc_id, source_guid, parent_file_id, name=None):
    modifications = ""
    if name is not None:
        modifications = f"""    m_Modifications:
    - target: {{fileID: 100, guid: {source_guid}, type: 3}}
      propertyPath: m_Name
      value: {name}
      objectReference: {{fileID: 0}}
"""
    else:
        modifications = "    m_Modifications: []\n"
    return f"""--- !u!1001 &{doc_id}
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    serializedVersion: 3
    m_TransformParent: {{fileID: {parent_file_id}}}
{modifications}    m_RemovedComponents: []
    m_RemovedGameObjects: []
    m_AddedGameObjects: []
    m_AddedComponents: []
  m_SourcePrefab: {{fileID: 100100000, guid: {source_guid}, type: 3}}
"""


def _write_fixture(root: Path) -> None:
    def write(rel, text):
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")

    def meta(rel, guid):
        write(rel + ".meta", f"fileFormatVersion: 2\nguid: {guid}\n")

    def prefab_source(rel, guid, yaml):
        write(rel, "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n" + yaml)
        meta(rel, guid)

    write(MODEL_PATH, "model")
    meta(MODEL_PATH, MODEL_GUID)
    for rel, guid in (
        ("Assets/Avatar/RuruneLike/Accessories/Nested1.prefab", NESTED1_GUID),
        ("Assets/Avatar/RuruneLike/Accessories/Nested2.prefab", NESTED2_GUID),
        ("Assets/Avatar/RuruneLike/Accessories/Nested3.prefab", NESTED3_GUID),
    ):
        prefab_source(rel, guid, "--- !u!1 &100\nGameObject:\n  m_Name: Nested\n")
    for rel, guid in (
        ("Assets/Suzuryg/FaceEmo/Prefabs/NestedDeps/EmoteLocker.prefab", CHILD1_GUID),
        ("Assets/Suzuryg/FaceEmo/Prefabs/NestedDeps/IndicatorSound.prefab", CHILD2_GUID),
    ):
        prefab_source(rel, guid, "--- !u!1 &200\nGameObject:\n  m_Name: Child\n")
    prefab_source(FX_PATH, FX_GUID, "--- !u!91 &300\nAnimatorController:\n  m_Name: FaceEmo_FX\n")
    write(
        PROJECT_PATH,
        "--- !u!114 &400\nMonoBehaviour:\n  m_Name: FaceEmoProject\n"
        f"  MARootObjectPrefab: {{fileID: 100, guid: {FACEEMO_GUID}, type: 3}}\n",
    )
    meta(PROJECT_PATH, PROJECT_GUID)
    write(MATERIAL_PATH, "material")
    meta(MATERIAL_PATH, MATERIAL_GUID)

    base_yaml = prefab_instance(2203179595978780941, MODEL_GUID, 0)
    base_yaml += prefab_instance(7920290582302360554, NESTED1_GUID, 22328107415187368)
    base_yaml += prefab_instance(7920290582620302607, NESTED2_GUID, 1509293180862876604)
    base_yaml += prefab_instance(7920290583165143328, NESTED3_GUID, 1493678754)
    base_yaml += f"""--- !u!4 &7920290582302360555 stripped
Transform:
  m_CorrespondingSourceObject: {{fileID: 123, guid: {NESTED1_GUID}, type: 3}}
  m_PrefabInstance: {{fileID: 7920290582302360554}}
  m_PrefabAsset: {{fileID: 0}}
"""
    prefab_source(BASE_PATH, BASE_GUID, base_yaml)

    # Generated FaceEmoPrefab mirrors the real Face Emo output: a root
    # GameObject referencing the generated FX controller and two nested MA
    # prefabs, plus a reference to the FaceEmoProject asset in the Variant.
    faceemo_yaml = f"""--- !u!1 &500
GameObject:
  m_Name: FaceEmoPrefab
--- !u!114 &501
MonoBehaviour:
  m_Name: FaceEmoLauncher
  animator: {{fileID: 9100000, guid: {FX_GUID}, type: 2}}
"""
    faceemo_yaml += prefab_instance(510, CHILD1_GUID, 502)
    faceemo_yaml += prefab_instance(520, CHILD2_GUID, 502)
    prefab_source(FACEEMO_PATH, FACEEMO_GUID, faceemo_yaml)

    # Saved avatar Variant: root PrefabInstance to the rurune-like Variant and
    # added FaceEmoPrefab nested prefab child, exactly like Batch.cs output.
    output_yaml = prefab_instance(8308768763239981924, BASE_GUID, 0, name="RuruneLikeAvatar")
    output_yaml += prefab_instance(4381002356639210128, FACEEMO_GUID, 1801620227589440514)
    output_yaml += f"""--- !u!114 &601 stripped
MonoBehaviour:
  m_Name: FaceEmoLauncher
  LatestBackup: {{fileID: 11400000, guid: {PROJECT_GUID}, type: 2}}
"""
    prefab_source(OUTPUT_PATH, OUTPUT_GUID, output_yaml)


def _guid_map(root: Path) -> dict:
    mapping = {}
    for meta in root.rglob("*.meta"):
        text = meta.read_text(encoding="utf-8")
        match = re.search(r"guid: ([0-9a-f]{32})", text)
        if match:
            mapping[match.group(1)] = meta.relative_to(root).as_posix()[:-len(".meta")]
    return mapping


def _dangling_refs(root: Path, deleted_paths, guid_to_path):
    remaining = {}
    for path in root.rglob("*"):
        if not path.is_file() or path.suffix == ".meta":
            continue
        rel = path.relative_to(root).as_posix()
        if any(rel == d or rel.startswith(d.rstrip("/") + "/") for d in deleted_paths):
            continue
        if path.suffix in {".prefab", ".asset", ".controller"}:
            remaining[rel] = path.read_text(encoding="utf-8")
    missing = []
    for rel, text in remaining.items():
        for ref in re.findall(r"guid: ([0-9a-f]{32})", text):
            target = guid_to_path.get(ref)
            if target and any(target == d or target.startswith(d.rstrip("/") + "/") for d in deleted_paths):
                missing.append((rel, ref, target))
    return missing


class RuruneLikeReferenceIntegrityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.work = Path(cls._tmp.name)
        cls.fixture = cls.work / "project"
        _write_fixture(cls.fixture)
        cls.harness = build_harness(cls.work / "harness")

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def deletion_order(self, paths):
        proc = subprocess.run(
            [str(self.harness), *paths],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=60,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        return [line for line in proc.stdout.splitlines() if line]

    def test_rurune_like_variant_chain_and_generated_prefab_refs_resolve(self):
        guid_to_path = _guid_map(self.fixture)
        output_text = (self.fixture / OUTPUT_PATH).read_text(encoding="utf-8")
        output_refs = re.findall(r"m_SourcePrefab: \{fileID: 100100000, guid: ([0-9a-f]{32})", output_text)
        self.assertEqual(output_refs, [BASE_GUID, FACEEMO_GUID])
        self.assertEqual(guid_to_path[FACEEMO_GUID], FACEEMO_PATH)
        self.assertEqual(guid_to_path[BASE_GUID], BASE_PATH)

        base_meta = self.fixture / (BASE_PATH + ".meta")
        self.assertIn(f"guid: {BASE_GUID}", base_meta.read_text(encoding="utf-8"))
        base_text = (self.fixture / BASE_PATH).read_text(encoding="utf-8")
        base_refs = re.findall(r"m_SourcePrefab: \{fileID: 100100000, guid: ([0-9a-f]{32})", base_text)
        self.assertEqual(base_refs, [MODEL_GUID, NESTED1_GUID, NESTED2_GUID, NESTED3_GUID])
        for ref in base_refs:
            self.assertIn(ref, guid_to_path)

        faceemo_text = (self.fixture / FACEEMO_PATH).read_text(encoding="utf-8")
        child_refs = re.findall(r"m_SourcePrefab: \{fileID: 100100000, guid: ([0-9a-f]{32})", faceemo_text)
        self.assertEqual(child_refs, [CHILD1_GUID, CHILD2_GUID])
        for ref in child_refs:
            self.assertIn(ref, guid_to_path)

    def test_rollback_order_never_leaves_a_prefab_referencing_deleted_faceemo_asset(self):
        guid_to_path = _guid_map(self.fixture)
        created_assets = [MATERIAL_PATH, GENERATED_DIR, FACEEMO_FOLDER, PROJECT_FOLDER, OUTPUT_PATH]
        fixed_order = self.deletion_order(created_assets)
        self.assertEqual(fixed_order, [OUTPUT_PATH, PROJECT_FOLDER, FACEEMO_FOLDER, GENERATED_DIR, MATERIAL_PATH])

        deleted = []
        for path in fixed_order:
            deleted.append(path)
            self.assertEqual(_dangling_refs(self.fixture, deleted, guid_to_path), [])

        old_order = [PROJECT_FOLDER, GENERATED_DIR, FACEEMO_FOLDER, OUTPUT_PATH]
        deleted = []
        faceemo_missing = False
        for path in old_order:
            deleted.append(path)
            missing = _dangling_refs(self.fixture, deleted, guid_to_path)
            if any(ref == FACEEMO_GUID and target == FACEEMO_PATH for _, ref, target in missing):
                faceemo_missing = True
        self.assertTrue(faceemo_missing)


if __name__ == "__main__":
    unittest.main()
