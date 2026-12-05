using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Collections;
using System.Text;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;
using Anatawa12.ContinuousAvatarUploader.Editor;

namespace KaihenFactory {
    public static class Batch {
        [Serializable] public class Job {
            public string selection_id, request_hash, avatar_name, avatar_prefab_guid, attempt_id;
            public string[] item_guids;
            public bool structural_preview;
        }
        [Serializable] public class Result {
            public string selection_id, request_hash, output_prefab_guid, output_prefab_path, upload_setting_id, state, attempt_id;
            public string output_sha256, output_meta_sha256, setting_sha256, setting_meta_sha256;
        }
        static GameObject Prefab(string guid) {
            var path = AssetDatabase.GUIDToAssetPath(guid);
            if (!path.StartsWith("Assets/", StringComparison.Ordinal) || !path.EndsWith(".prefab", StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("Imported prefab not found");
            var asset = AssetDatabase.LoadAssetAtPath<GameObject>(path);
            if (asset == null || PrefabUtility.GetPrefabAssetType(asset) == PrefabAssetType.Model)
                throw new InvalidOperationException("Editable prefab required");
            if (asset.GetComponentsInChildren<Transform>(true).Any(t => GameObjectUtility.GetMonoBehavioursWithMissingScriptCount(t.gameObject) > 0))
                throw new InvalidOperationException("Missing scripts");
            return asset;
        }
        static Component[] Components(GameObject obj, string type) =>
            obj.GetComponentsInChildren<Component>(true).Where(c => c != null && c.GetType().FullName == type).ToArray();
        static void Folder(string path) {
            if (AssetDatabase.IsValidFolder(path)) return;
            var parent = Path.GetDirectoryName(path).Replace('\\', '/');
            Folder(parent);
            if (string.IsNullOrEmpty(AssetDatabase.CreateFolder(parent, Path.GetFileName(path))))
                throw new IOException("Cannot create output folder");
        }
        [Serializable] sealed class DependencyFile {
            public string path, sha256;
        }
        [Serializable] sealed class UploadEvent {
            public DependencyFile[] dependencies;
            public int schema_version = 1;
            public string event_id, event_type = "upload", selection_id, request_hash,
                output_prefab_guid, prefab_sha256, upload_setting_id, platform = "windows",
                upload_result = "success", blueprint_id, occurred_at, source = "manual_content_manager";
        }
        // CAU 0.3.12 calls its finished event even after a continued error.
        // Observe its existing operation; never invoke or control its upload entry points.
        sealed class ObservedUpload {
            public object progress;
            public int index, errors;
            public string settingPath, requestHash, prefabGuid, fingerprint;
            public DependencyFile[] dependencies;
        }
        static ObservedUpload observed;
        const string CauSource = "cau_0_3_12";
        const string ManualSource = "manual_content_manager";

        [InitializeOnLoadMethod]
        static void ObserveCau() {
            if (Application.isBatchMode) return;
            try {
                var assembly = typeof(AvatarUploadSetting).Assembly;
                var package = UnityEditor.PackageManager.PackageInfo.FindForAssembly(assembly);
                if (package == null || package.version != "0.3.12")
                    throw new InvalidOperationException("Unsupported CAU version");
                var orchestrator = assembly.GetType("Anatawa12.ContinuousAvatarUploader.Editor.UploadOrchestrator", true);
                var flags = BindingFlags.Static | BindingFlags.Public;
                var start = orchestrator.GetEvent("OnUploadSingleAvatarStarted", flags);
                var finish = orchestrator.GetEvent("OnUploadSingleAvatarFinished", flags);
                if (start == null || finish == null) throw new InvalidOperationException("CAU observation events missing");
                var startHandler = Delegate.CreateDelegate(start.EventHandlerType,
                    typeof(Batch).GetMethod(nameof(OnCauStart), BindingFlags.Static | BindingFlags.NonPublic));
                var finishHandler = Delegate.CreateDelegate(finish.EventHandlerType,
                    typeof(Batch).GetMethod(nameof(OnCauFinish), BindingFlags.Static | BindingFlags.NonPublic));
                start.AddEventHandler(null, startHandler);
                try { finish.AddEventHandler(null, finishHandler); }
                catch { start.RemoveEventHandler(null, startHandler); throw; }
            } catch (Exception ex) {
                Debug.LogWarning("KaihenFactory: automatic CAU recording unavailable. Use manual confirmation. " + ex.GetType().Name);
            }
        }

        static bool IsGeneratedSetting(AvatarUploadSetting setting) {
            if (setting == null) return false;
            var path = AssetDatabase.GetAssetPath(setting);
            var id = Path.GetFileNameWithoutExtension(path);
            return Guid.TryParseExact(id, "D", out _) &&
                path == "Assets/Uploader/KaihenFactory/" + id + ".asset";
        }
        static object ProgressField(object progress, string name) =>
            (progress.GetType().GetField(name, BindingFlags.Instance | BindingFlags.Public)
                ?? throw new InvalidOperationException("CAU progress field missing: " + name)).GetValue(progress);
        static int ErrorCount(object progress) =>
            ((IList)ProgressField(progress, "uploadErrors")).Count;
        static bool WindowsUpload(object progress, AvatarUploadSetting setting) =>
            ProgressField(progress, "uploadingTargetPlatform").ToString() == "Windows" && setting.windows.enabled &&
            (EditorUserBuildSettings.activeBuildTarget == BuildTarget.StandaloneWindows ||
             EditorUserBuildSettings.activeBuildTarget == BuildTarget.StandaloneWindows64);

        // Use the same identity checks for observed and manually confirmed uploads.
        static (Result result, GameObject prefab, Component pipeline, string root, string path, string dir)
            ResolveUpload(AvatarUploadSetting setting) {
            if (!IsGeneratedSetting(setting) || !setting.windows.enabled)
                throw new InvalidOperationException("Choose a generated Windows CAU setting");
            var settingPath = AssetDatabase.GetAssetPath(setting);
            var id = Path.GetFileNameWithoutExtension(settingPath);
            var root = Directory.GetParent(Application.dataPath).FullName;
            var local = Path.Combine(root, ".kaihenfactory");
            var dir = Path.Combine(local, "events");
            var resultPath = Path.Combine(local, "results", id + ".json");
            var path = "Assets/KaihenFactory/Prefabs/" + id + ".prefab";
            foreach (var f in new[] { resultPath, Path.Combine(root, path), Path.Combine(root, settingPath), dir }) {
                for (var part = f; part != root; part = Path.GetDirectoryName(part)) {
                    if (string.IsNullOrEmpty(part)) throw new InvalidOperationException("Path outside project");
                    if ((File.Exists(part) || Directory.Exists(part)) &&
                        (File.GetAttributes(part) & FileAttributes.ReparsePoint) != 0)
                        throw new InvalidOperationException("Link in upload or history path");
                }
            }
            var result = JsonUtility.FromJson<Result>(File.ReadAllText(resultPath));
            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(path);
            if (result == null || prefab == null || result.selection_id != id || result.state != "cau_registered" ||
                result.upload_setting_id != settingPath || result.output_prefab_path != path ||
                result.output_prefab_guid != AssetDatabase.AssetPathToGUID(path) ||
                setting.avatarDescriptor == null ||
                setting.avatarDescriptor.TryResolve() != Components(prefab, "VRC.SDK3.Avatars.Components.VRCAvatarDescriptor").Single())
                throw new InvalidOperationException("CAU setting and saved output do not match");
            return (result, prefab, Components(prefab, "VRC.Core.PipelineManager").Single(), root, path, dir);
        }
        static string Fingerprint(AvatarUploadSetting setting, GameObject prefab, Component pipeline, bool allowDirtyPipeline) {
            var text = new StringBuilder();
            void Add(UnityEngine.Object obj) {
                if (EditorUtility.IsDirty(obj) && !(allowDirtyPipeline && obj == pipeline))
                    throw new InvalidOperationException("Unsaved avatar or CAU setting");
                var json = EditorJsonUtility.ToJson(obj);
                if (obj == pipeline)
                    json = System.Text.RegularExpressions.Regex.Replace(json, "\"blueprintId\"\\s*:\\s*\"[^\"]*\"", "\"blueprintId\":\"\"");
                text.Append(json.Length).Append(':').Append(json);
            }
            Add(setting);
            foreach (var transform in prefab.GetComponentsInChildren<Transform>(true)) {
                Add(transform.gameObject);
                foreach (var component in transform.GetComponents<Component>()) {
                    if (component == null) throw new InvalidOperationException("Missing prefab component");
                    Add(component);
                }
            }
            using (var sha = System.Security.Cryptography.SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(Encoding.UTF8.GetBytes(text.ToString())));
        }
        // AssetDatabase supplies the reference graph; record physical project-local
        // files, not Unity instance IDs. The root prefab is hashed separately after
        // CAU assigns its Blueprint ID.
        static DependencyFile[] Dependencies(string root, string prefabPath, string settingPath) {
            var prefix = Path.GetFullPath(root).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar)
                + Path.DirectorySeparatorChar;
            var comparison = Application.platform == RuntimePlatform.WindowsEditor
                ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
            var files = new System.Collections.Generic.SortedDictionary<string, string>(StringComparer.Ordinal);
            void Add(string physical, bool required) {
                var full = Path.GetFullPath(physical);
                if (!full.StartsWith(prefix, comparison))
                    throw new InvalidOperationException("Dependency outside project");
                for (var part = full; part.StartsWith(prefix, comparison); part = Path.GetDirectoryName(part)) {
                    if ((File.Exists(part) || Directory.Exists(part)) &&
                        (File.GetAttributes(part) & FileAttributes.ReparsePoint) != 0)
                        throw new InvalidOperationException("Linked dependency");
                }
                var relative = full.Substring(prefix.Length).Replace('\\', '/');
                if (!(relative.StartsWith("Assets/", StringComparison.Ordinal) ||
                    relative.StartsWith("Packages/", StringComparison.Ordinal) ||
                    relative.StartsWith("Library/PackageCache/", StringComparison.Ordinal) ||
                    relative == "ProjectSettings/ProjectVersion.txt"))
                    throw new InvalidOperationException("Unsupported dependency location");
                if (Directory.Exists(full) || (required && !File.Exists(full)))
                    throw new InvalidOperationException("Missing dependency file");
                files[relative] = File.Exists(full) ? FileSha256(full) : "";
            }
            foreach (var path in AssetDatabase.GetDependencies(new[] { prefabPath, settingPath }, true)
                .Concat(new[] { prefabPath, settingPath }).Distinct(StringComparer.Ordinal)) {
                if (path == "Resources/unity_builtin_extra" || path == "Library/unity default resources") continue;
                string physical;
                if (path.StartsWith("Assets/", StringComparison.Ordinal)) {
                    physical = Path.Combine(root, path);
                } else if (path.StartsWith("Packages/", StringComparison.Ordinal)) {
                    var package = UnityEditor.PackageManager.PackageInfo.FindForAssetPath(path);
                    if (package == null || !path.StartsWith(package.assetPath + "/", StringComparison.Ordinal))
                        throw new InvalidOperationException("Unresolved package dependency");
                    physical = Path.Combine(package.resolvedPath, path.Substring(package.assetPath.Length + 1));
                } else {
                    throw new InvalidOperationException("Unknown dependency location");
                }
                if (path != prefabPath) {
                    if (AssetDatabase.LoadAllAssetsAtPath(path).Any(obj => obj != null && EditorUtility.IsDirty(obj)))
                        throw new InvalidOperationException("Unsaved dependency");
                    Add(physical, true);
                }
                Add(physical + ".meta", path.StartsWith("Assets/", StringComparison.Ordinal));
            }
            Add(Path.Combine(root, "Packages/manifest.json"), true);
            Add(Path.Combine(root, "Packages/packages-lock.json"), false);
            Add(Path.Combine(root, "Packages/vpm-manifest.json"), true);
            Add(Path.Combine(root, "ProjectSettings/ProjectVersion.txt"), true);
            return files.Select(p => new DependencyFile { path = p.Key, sha256 = p.Value }).ToArray();
        }

        static bool SameDependencies(DependencyFile[] left, DependencyFile[] right) =>
            left != null && right != null && left.Length == right.Length &&
            left.Zip(right, (a, b) => a.path == b.path && a.sha256 == b.sha256).All(equal => equal);

        static void OnCauStart(object progress, AvatarUploadSetting setting) {
            observed = null;
            if (!IsGeneratedSetting(setting)) return;
            try {
                if (!WindowsUpload(progress, setting)) return;
                var input = ResolveUpload(setting);
                observed = new ObservedUpload {
                    progress = progress, index = (int)ProgressField(progress, "uploadingAvatarIndex"),
                    errors = ErrorCount(progress), settingPath = input.result.upload_setting_id,
                    requestHash = input.result.request_hash, prefabGuid = input.result.output_prefab_guid,
                    fingerprint = Fingerprint(setting, input.prefab, input.pipeline, false),
                    dependencies = Dependencies(input.root, input.path, input.result.upload_setting_id)
                };
            } catch (Exception ex) {
                Debug.LogWarning("KaihenFactory: upload observation not started. Manual confirmation required. " + ex.GetType().Name);
            }
        }
        static void OnCauFinish(object progress, AvatarUploadSetting setting) {
            var start = observed;
            observed = null;
            if (start == null) return;
            try {
                if (!ReferenceEquals(progress, start.progress) ||
                    (int)ProgressField(progress, "uploadingAvatarIndex") != start.index ||
                    !WindowsUpload(progress, setting) || ErrorCount(progress) != start.errors) return;
                var input = ResolveUpload(setting);
                if (input.result.upload_setting_id != start.settingPath || input.result.request_hash != start.requestHash ||
                    input.result.output_prefab_guid != start.prefabGuid ||
                    Fingerprint(setting, input.prefab, input.pipeline, true) != start.fingerprint)
                    throw new InvalidOperationException("Upload input changed");
                // CAU assigns the Blueprint ID to the prefab during its upload.
                // Only save the matching asset after checking that other serialized values did not change.
                AssetDatabase.SaveAssetIfDirty(new GUID(input.result.output_prefab_guid));
                WriteUploadEvent(setting, CauSource, false, start.dependencies);
            } catch (Exception ex) {
                Debug.LogWarning("KaihenFactory: CAU result not recorded. Manual confirmation required. " + ex.GetType().Name);
            }
        }
        [Serializable] sealed class CatalogUpload {
            public string selection_id, state, platform, upload_setting_id, output_prefab_guid;
        }
        [Serializable] sealed class UploadCatalog {
            public int schema_version;
            public CatalogUpload[] uploads;
        }
        // Explicit launch from the selector, never an automatic upload or a startup hook.
        public static void OpenReview() {
            if (Application.isBatchMode) return;
            EditorApplication.delayCall += SelectPendingUploads;
        }

        [MenuItem("Tools/KaihenFactory/Select pending CAU settings")]
        static void SelectPendingUploads() {
            try {
                var root = Directory.GetParent(Application.dataPath).FullName;
                var path = Path.Combine(root, "Library/KaihenFactory/catalog.json");
                if (!File.Exists(path))
                    throw new InvalidOperationException("Refresh the KaihenFactory catalog first");
                var catalogTime = File.GetLastWriteTimeUtc(path);
                foreach (var name in new[] { "requests", "results", "events" }) {
                    var dir = Path.Combine(root, ".kaihenfactory", name);
                    if (Directory.Exists(dir) &&
                        (Directory.GetLastWriteTimeUtc(dir) > catalogTime ||
                         Directory.EnumerateFiles(dir, "*.json").Any(f => File.GetLastWriteTimeUtc(f) > catalogTime)))
                        throw new InvalidOperationException("History has changed. Refresh the KaihenFactory catalog first.");
                }
                var catalog = JsonUtility.FromJson<UploadCatalog>(File.ReadAllText(path));
                if (catalog == null || catalog.schema_version != 1 || catalog.uploads == null)
                    throw new InvalidOperationException("Refresh the KaihenFactory catalog first");
                var settings = catalog.uploads
                    .Where(row => row.platform == "windows" && row.state == "cau_registered")
                    .Select(row => {
                        if (!Guid.TryParseExact(row.selection_id, "D", out _) ||
                            row.upload_setting_id != "Assets/Uploader/KaihenFactory/" + row.selection_id + ".asset")
                            throw new InvalidOperationException("Invalid pending setting; refresh the catalog");
                        var setting = AssetDatabase.LoadAssetAtPath<AvatarUploadSetting>(row.upload_setting_id);
                        var input = ResolveUpload(setting);
                        if (input.result.output_prefab_guid != row.output_prefab_guid)
                            throw new InvalidOperationException("Pending output changed; refresh the catalog");
                        return (UnityEngine.Object)setting;
                    }).Distinct().ToArray();
                if (settings.Length == 0) {
                    Selection.objects = Array.Empty<UnityEngine.Object>();
                    EditorUtility.DisplayDialog("KaihenFactory", "No pending CAU settings in the last synchronized catalog.", "OK");
                    return;
                }
                Selection.objects = settings;
                EditorUtility.FocusProjectWindow();
            } catch (Exception ex) {
                EditorUtility.DisplayDialog("KaihenFactory", ex.Message, "OK");
            }
        }

        [MenuItem("Assets/KaihenFactory/Record confirmed Windows upload", true)]
        static bool CanRecordUpload() => IsGeneratedSetting(Selection.activeObject as AvatarUploadSetting);

        [MenuItem("Assets/KaihenFactory/Record confirmed Windows upload")]
        static void RecordUpload() {
            try {
                WriteUploadEvent(Selection.activeObject as AvatarUploadSetting, ManualSource, true);
            } catch (Exception ex) {
                EditorUtility.DisplayDialog("KaihenFactory", ex.Message, "OK");
            }
        }
        static void WriteUploadEvent(AvatarUploadSetting setting, string source, bool manual, DependencyFile[] before = null) {
            var input = ResolveUpload(setting);
            var result = input.result;
            if (EditorUtility.IsDirty(input.prefab) || EditorUtility.IsDirty(input.pipeline) || EditorUtility.IsDirty(setting))
                throw new InvalidOperationException("Save the prefab and setting first");
            var blueprint = new SerializedObject(input.pipeline).FindProperty("blueprintId")?.stringValue;
            if (blueprint == null || !blueprint.StartsWith("avtr_", StringComparison.Ordinal) ||
                !Guid.TryParseExact(blueprint.Substring(5), "D", out _))
                throw new InvalidOperationException("No saved avatar Blueprint ID");
            string hash;
            using (var sha = System.Security.Cryptography.SHA256.Create())
            using (var stream = File.OpenRead(Path.Combine(input.root, input.path)))
                hash = BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant();
            if (manual && !EditorUtility.DisplayDialog("Record confirmed upload",
                "Have you verified this exact avatar and current Windows upload in VRChat Content Manager? This records your confirmation, not a CAU notification.",
                "Record confirmation", "Cancel")) return;
            DependencyFile[] dependencies = null;
            if (manual) {
                try { dependencies = Dependencies(input.root, input.path, result.upload_setting_id); }
                catch (Exception ex) {
                    Debug.LogWarning("KaihenFactory: dependency snapshot unavailable; recording historical confirmation only. " + ex.GetType().Name);
                }
            } else {
                dependencies = Dependencies(input.root, input.path, result.upload_setting_id);
                if (!SameDependencies(before, dependencies))
                    throw new InvalidOperationException("Upload dependencies changed");
            }
            var evt = new UploadEvent {
                dependencies = dependencies,
                event_id = Guid.NewGuid().ToString(), selection_id = result.selection_id, request_hash = result.request_hash,
                output_prefab_guid = result.output_prefab_guid, prefab_sha256 = hash,
                upload_setting_id = result.upload_setting_id, blueprint_id = blueprint,
                occurred_at = DateTime.UtcNow.ToString("O"), source = source
            };
            Directory.CreateDirectory(input.dir);
            var dest = Path.Combine(input.dir, evt.event_id + ".json");
            File.WriteAllText(dest + ".tmp", JsonUtility.ToJson(evt, true));
            File.Move(dest + ".tmp", dest);
            if (manual) EditorUtility.DisplayDialog("KaihenFactory", "Local confirmation recorded.", "OK");
        }

        // Version-pinned upstream defaults. Do not change inherited settings or source assets.
        static Type ComponentType(string fullName) {
            var types = AppDomain.CurrentDomain.GetAssemblies()
                .Select(a => a.GetType(fullName, false)).Where(t => t != null).ToArray();
            if (types.Length != 1 || !typeof(MonoBehaviour).IsAssignableFrom(types[0]))
                throw new InvalidOperationException("Required component unavailable: " + fullName);
            return types[0];
        }

        static void RootDefault(GameObject root, string fullName) {
            var type = ComponentType(fullName);
            var existing = root.GetComponentsInChildren(type, true);
            if (existing.Length == 0) {
                if (root.AddComponent(type) == null)
                    throw new InvalidOperationException("Cannot add " + fullName);
            } else if (existing.Length != 1 || existing[0].gameObject != root) {
                throw new InvalidOperationException("Conflicting component placement: " + fullName);
            }
        }

        static void ApplyStandardAdjustments(GameObject root) {
            const string llc = "io.github.azukimochi.LightLimitChangerSettings";
            const string floor = "Narazaka.VRChat.FloorAdjuster.FloorAdjuster";
            const string skeleton = "Narazaka.VRChat.FloorAdjuster.SkeletalFloorAdjuster";
            const string aao = "Anatawa12.AvatarOptimizer.TraceAndOptimize";
            const string lac = "dev.limitex.avatar.compressor.TextureCompressor";

            // LLC v1.14.4: instantiate the project's configured prefab if available;
            // otherwise use the upstream package prefab with its menu installer.
            var lights = Components(root, llc);
            if (lights.Length > 1)
                throw new InvalidOperationException("Multiple Light Limit Changer settings");
            if (lights.Length == 0) {
                var lightPrefab = AssetDatabase.LoadAssetAtPath<GameObject>("Assets/LightLimitChanger/Light Limit Changer.prefab");
                if (lightPrefab == null)
                    lightPrefab = AssetDatabase.LoadAssetAtPath<GameObject>("Packages/io.github.azukimochi.light-limit-changer/Light Limit Changer.prefab");
                if (lightPrefab == null || Components(lightPrefab, llc).Length != 1 ||
                    Components(lightPrefab, "nadena.dev.modular_avatar.core.ModularAvatarMenuInstaller").Length != 1)
                    throw new InvalidOperationException("Official Light Limit Changer prefab unavailable");
                if (PrefabUtility.InstantiatePrefab(lightPrefab, root.transform) == null)
                    throw new InvalidOperationException("Cannot add Light Limit Changer");
            }

            // Floor Adjuster v1.1.2: equivalent to the upstream Setup FloorAdjuster
            // initial marker at zero height. Actual shoe height remains a preview decision.
            var floors = Components(root, floor).Concat(Components(root, skeleton)).ToArray();
            if (floors.Length > 1)
                throw new InvalidOperationException("Multiple Floor Adjuster settings");
            if (floors.Length == 0) {
                var animator = root.GetComponent<Animator>();
                if (animator == null || !animator.isHuman || animator.GetBoneTransform(HumanBodyBones.Hips) == null)
                    throw new InvalidOperationException("Humanoid avatar required for default Floor Adjuster");
                var marker = new GameObject("FloorAdjuster");
                marker.transform.SetParent(root.transform, false);
                marker.transform.position = root.transform.position;
                marker.transform.rotation = Quaternion.identity;
                marker.transform.localScale = Vector3.one;
                if (marker.AddComponent(ComponentType(skeleton)) == null)
                    throw new InvalidOperationException("Cannot add Floor Adjuster");
            }

            // AAO 1.9.20 supports adding TraceAndOptimize with its default configuration.
            // LAC 0.9.0 applies its Balanced preset on Reset when first added.
            RootDefault(root, aao);
            RootDefault(root, lac);
        }

        // Preserve supplied MA/VRCFury configuration. For explicitly compatible
        // humanoid outfits with no author-supplied setup, invoke MA's official tool.
        static void ApplyOutfit(GameObject root, GameObject outfit, bool structuralPreview) {
            var mergers = outfit.GetComponentsInChildren<nadena.dev.modular_avatar.core.ModularAvatarMergeArmature>(true);
            var configured = outfit.GetComponentsInChildren<Component>(true).Any(c => c != null &&
                (c.GetType().Namespace?.StartsWith("nadena.dev.modular_avatar", StringComparison.Ordinal) == true ||
                 c.GetType().Namespace?.StartsWith("VF.", StringComparison.Ordinal) == true ||
                 c.GetType().FullName == "VRCFury"));
            var animator = outfit.GetComponent<Animator>();
            var baseAnimator = root.GetComponent<Animator>();
            if (!structuralPreview && !configured && animator != null && animator.isHuman &&
                outfit.GetComponentsInChildren<SkinnedMeshRenderer>(true).Length > 0) {
                var hips = animator.GetBoneTransform(HumanBodyBones.Hips);
                if (hips == null || hips.parent == outfit.transform || !hips.IsChildOf(outfit.transform) ||
                    baseAnimator == null || !baseAnimator.isHuman || baseAnimator.GetBoneTransform(HumanBodyBones.Hips) == null)
                    throw new InvalidOperationException("Unsupported humanoid outfit hierarchy");
                nadena.dev.modular_avatar.core.editor.SetupOutfit.SetupOutfitUI(outfit);
                mergers = outfit.GetComponentsInChildren<nadena.dev.modular_avatar.core.ModularAvatarMergeArmature>(true);
                if (mergers.Length == 0)
                    throw new InvalidOperationException("Modular Avatar did not configure the outfit");
            }
            var mapped = new System.Collections.Generic.HashSet<Transform>();
            var baseHips = baseAnimator != null && baseAnimator.isHuman
                ? baseAnimator.GetBoneTransform(HumanBodyBones.Hips) : null;
            foreach (var merger in mergers) {
                var target = merger.mergeTargetObject;
                if (target == null || !target.transform.IsChildOf(root.transform) ||
                    target.transform.IsChildOf(outfit.transform))
                    throw new InvalidOperationException("Outfit armature merge target cannot be resolved");
                var mapping = merger.GetBonesMapping();
                if (mapping == null || mapping.Count == 0)
                    throw new InvalidOperationException("Outfit armature mapping is empty");
                if (structuralPreview) {
                    if (baseHips == null || baseHips.parent == null ||
                        (target.transform != baseHips.parent && !target.transform.IsChildOf(baseHips.parent)))
                        throw new InvalidOperationException("Preview requires a merge target on the base avatar skeleton");
                    foreach (var pair in mapping) {
                        if (pair.Item1 == null || pair.Item2 == null ||
                            !pair.Item1.IsChildOf(baseHips.parent) || !pair.Item2.IsChildOf(outfit.transform))
                            throw new InvalidOperationException("Preview bone mapping leaves the selected skeletons");
                        mapped.Add(pair.Item2);
                    }
                    mapped.Add(merger.transform);
                }
            }
            if (structuralPreview) {
                var meshes = outfit.GetComponentsInChildren<SkinnedMeshRenderer>(true);
                if (mergers.Length == 0 || meshes.Length == 0 ||
                    meshes.Any(mesh => mesh.sharedMesh == null || mesh.bones.Length == 0 ||
                        mesh.bones.Any(bone => bone == null || !mapped.Contains(bone))))
                    throw new InvalidOperationException("Preview requires supplied Modular Avatar mappings for all clothing bones; confirm compatibility manually if needed");
            }
        }

        static string FileSha256(string path) {
            using (var stream = File.OpenRead(path))
            using (var sha = System.Security.Cryptography.SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant();
        }

        public static void Run() {
            var data = Path.Combine(Directory.GetParent(Application.dataPath).FullName, "Library/KaihenFactory");
            var job = JsonUtility.FromJson<Job>(File.ReadAllText(Path.Combine(data, "upload-request.json")));
            if (!Guid.TryParseExact(job.selection_id, "D", out _) || !Guid.TryParseExact(job.attempt_id, "D", out _) || job.item_guids == null || (job.structural_preview && job.item_guids.Length == 0) ||
                string.IsNullOrWhiteSpace(job.avatar_name)) throw new InvalidOperationException("Incomplete request");
            var avatar = Prefab(job.avatar_prefab_guid);
            var items = job.item_guids.Select(Prefab).ToArray();
            const string desc = "VRC.SDK3.Avatars.Components.VRCAvatarDescriptor";
            const string pipe = "VRC.Core.PipelineManager";
            var descriptors = Components(avatar, desc);
            var pipelines = Components(avatar, pipe);
            if (descriptors.Length != 1 || descriptors[0].gameObject != avatar ||
                pipelines.Length != 1 || pipelines[0].gameObject != avatar)
                throw new InvalidOperationException("Expected one root descriptor and pipeline manager");
            foreach (var item in items)
                if (Components(item, desc).Length != 0 || Components(item, pipe).Length != 0)
                    throw new InvalidOperationException("Outfit contains an avatar descriptor or pipeline manager");
            var output = "Assets/KaihenFactory/Prefabs/" + job.selection_id + ".prefab";
            var cau = "Assets/Uploader/KaihenFactory/" + job.selection_id + ".asset";
            foreach (var path in new[] { output, cau })
                if (File.Exists(path) || File.Exists(path + ".meta") || AssetDatabase.LoadMainAssetAtPath(path) != null)
                    throw new InvalidOperationException("Existing output; never overwrite");
            EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
            var instance = (GameObject)PrefabUtility.InstantiatePrefab(avatar);
            try {
                instance.name = job.avatar_name;
                var manager = Components(instance, pipe).Single();
                var serialized = new SerializedObject(manager);
                var blueprint = serialized.FindProperty("blueprintId");
                if (blueprint == null) throw new InvalidOperationException("Blueprint field missing");
                blueprint.stringValue = "";
                serialized.ApplyModifiedPropertiesWithoutUndo();
                PrefabUtility.RecordPrefabInstancePropertyModifications(manager);
                foreach (var item in items) {
                    var outfit = (GameObject)PrefabUtility.InstantiatePrefab(item, instance.transform);
                    if (outfit == null) throw new InvalidOperationException("Outfit instantiation failed");
                    outfit.transform.localPosition = item.transform.localPosition;
                    outfit.transform.localRotation = item.transform.localRotation;
                    outfit.transform.localScale = item.transform.localScale;
                    ApplyOutfit(instance, outfit, job.structural_preview);
                }
                ApplyStandardAdjustments(instance);
                Folder("Assets/KaihenFactory/Prefabs"); Folder("Assets/Uploader/KaihenFactory");
                var saved = PrefabUtility.SaveAsPrefabAsset(instance, output, out bool success);
                if (!success || saved == null || PrefabUtility.GetPrefabAssetType(saved) != PrefabAssetType.Variant)
                    throw new InvalidOperationException("Variant save failed; preserve partial output");
                var setting = ScriptableObject.CreateInstance<AvatarUploadSetting>();
                setting.avatarName = job.avatar_name;
                setting.avatarDescriptor = new MaySceneReference(Components(saved, desc).Single());
                setting.windows.enabled = true; setting.quest.enabled = false; setting.ios.enabled = false;
                foreach (var platform in new[] { setting.windows, setting.quest, setting.ios }) platform.gitEnabled = false;
                AssetDatabase.CreateAsset(setting, cau);
                AssetDatabase.SaveAssets();
                var result = new Result { selection_id = job.selection_id, request_hash = job.request_hash,
                    attempt_id = job.attempt_id,
                    output_prefab_guid = AssetDatabase.AssetPathToGUID(output), output_prefab_path = output,
                    upload_setting_id = cau, state = "cau_registered",
                    output_sha256 = FileSha256(output), output_meta_sha256 = FileSha256(output + ".meta"),
                    setting_sha256 = FileSha256(cau), setting_meta_sha256 = FileSha256(cau + ".meta") };
                var target = Path.Combine(data, "batch-result.json");
                File.WriteAllText(target + ".tmp", JsonUtility.ToJson(result, true));
                File.Move(target + ".tmp", target);
            } finally { UnityEngine.Object.DestroyImmediate(instance); }
        }
    }
}
