from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[1]


class Issue42And53ContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.batch = (ROOT / "unity/Editor/Batch.cs").read_text(encoding="utf-8")
        cls.main = (ROOT / "src/main.rs").read_text(encoding="utf-8")
        cls.unitypackage = (ROOT / "src/kaihen_runtime/unitypackage.rs").read_text(encoding="utf-8")

    def test_face_emo_skips_avatar_without_head_face_mesh(self):
        method = self.batch.index("static bool HasAvatarFace(GameObject root)")
        guard = self.batch.index("if (!HasAvatarFace(root))", method)
        initializer = self.batch.index("var descriptor = Components(root, DescriptorType)", guard)
        self.assertLess(guard, initializer)
        self.assertIn("GetBoneTransform(HumanBodyBones.Head)", self.batch[method:guard])
        self.assertIn("blendShapeCount > 0", self.batch[method:guard])
        self.assertIn("FaceEmo initialization skipped", self.batch[guard:initializer])

    def test_face_emo_editor_components_are_removed_after_precheck(self):
        precheck = self.batch.index("KaihenFaceEmoPrecheck.Check(new FaceEmoPrecheckOptions")
        strip = self.batch.index("StripFaceEmoEditorComponents(instance, warnings)")
        self.assertLess(precheck, strip)
        for component in ("FaceEmoLauncherComponent", "MenuRepositoryComponent", "RestorationCheckpoint"):
            self.assertIn(f"GetComponentsInChildren<{component}>(true)", self.batch)

    def test_panic_hook_precedes_cli_dispatch(self):
        main = self.main[self.main.index("fn main() -> eframe::Result<()>"):]
        hook = main.index("std::panic::set_hook")
        cli = main.index("try_run_cli_subcommand()")
        self.assertLess(hook, cli)

    def test_inspect_project_drop_reports_final_cleanup_failure(self):
        drop = self.unitypackage.index("impl Drop for InspectProject")
        end = self.unitypackage.index("/// Stage unimported", drop)
        body = self.unitypackage[drop:end]
        self.assertIn("remove_dir_all", body)
        self.assertIn("attempt == 10", body)
        self.assertIn("eprintln!", body)


if __name__ == "__main__":
    unittest.main()
