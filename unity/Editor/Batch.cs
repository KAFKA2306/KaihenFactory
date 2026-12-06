using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Collections;
using System.Collections.Generic;
using System.Text;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;
using Anatawa12.ContinuousAvatarUploader.Editor;

namespace KaihenFactory {
    public static class Batch {
        const string PrefabDirectory = "Assets/KaihenFactory/Prefabs";
        const string MaterialDirectory = "Assets/KaihenFactory/Materials";
        const string SettingDirectory = "Assets/Uploader/KaihenFactory";
        const string DescriptorType = "VRC.SDK3.Avatars.Components.VRCAvatarDescriptor";
        const string PipelineType = "VRC.Core.PipelineManager";
        [Serializable] public class OverrideSpec {
            public string kind;
            public string target_path;
            public string name;
            public float value;
            public bool enabled;
            public float[] rgba;
        }
        [Serializable] public class ItemRemoval {
            public int item_index;
            public string target;
        }
        [Serializable] public class Job {
            public string selection_id, request_hash, avatar_name, avatar_prefab_guid, attempt_id, blueprint_id;
            public string[] item_guids, platforms, remove_objects, item_attach_targets;
            public ItemRemoval[] item_removals;
            public OverrideSpec[] overrides;
            public bool has_floor_adjust_offset;
            public float floor_adjust_offset;
        }
        [Serializable] public class Result {
            public string selection_id, request_hash, output_prefab_guid, output_prefab_path, upload_setting_id, state, attempt_id;
            public string output_sha256, output_meta_sha256, setting_sha256, setting_meta_sha256;
            public string requested_blueprint_id;
            public string[] platforms;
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
            public string settingPath, requestHash, prefabGuid, fingerprint, platform, blueprintId;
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
                path == SettingDirectory + "/" + id + ".asset";
        }
        static object ProgressField(object progress, string name) =>
            (progress.GetType().GetField(name, BindingFlags.Instance | BindingFlags.Public)
                ?? throw new InvalidOperationException("CAU progress field missing: " + name)).GetValue(progress);
        static int ErrorCount(object progress) =>
            ((IList)ProgressField(progress, "uploadErrors")).Count;
        static string CurrentPlatform() {
            switch (EditorUserBuildSettings.activeBuildTarget) {
                case BuildTarget.StandaloneWindows:
                case BuildTarget.StandaloneWindows64: return "windows";
                case BuildTarget.Android: return "quest";
                case BuildTarget.iOS: return "ios";
                default: return null;
            }
        }
        static bool PlatformEnabled(AvatarUploadSetting setting, string platform) =>
            platform == "windows" ? setting.windows.enabled :
            platform == "quest" ? setting.quest.enabled :
            platform == "ios" && setting.ios.enabled;

        static string ObservedPlatform(object progress, AvatarUploadSetting setting) {
            var target = ProgressField(progress, "uploadingTargetPlatform").ToString();
            var platform = target == "Windows" ? "windows" : target == "Android" ? "quest" : target == "iOS" ? "ios" : null;
            return platform != null && platform == CurrentPlatform() && PlatformEnabled(setting, platform) ? platform : null;
        }

        // Use the same identity checks for observed and manually confirmed uploads.
        static (Result result, GameObject prefab, Component pipeline, string root, string path, string dir)
            ResolveUpload(AvatarUploadSetting setting) {
            if (!IsGeneratedSetting(setting) || !(setting.windows.enabled || setting.quest.enabled || setting.ios.enabled))
                throw new InvalidOperationException("Choose a generated CAU setting");
            var settingPath = AssetDatabase.GetAssetPath(setting);
            var id = Path.GetFileNameWithoutExtension(settingPath);
            var root = Directory.GetParent(Application.dataPath).FullName;
            var local = Path.Combine(root, ".kaihenfactory");
            var dir = Path.Combine(local, "events");
            var resultPath = Path.Combine(local, "results", id + ".json");
            var path = PrefabDirectory + "/" + id + ".prefab";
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
                setting.avatarDescriptor.TryResolve() != Components(prefab, DescriptorType).Single())
                throw new InvalidOperationException("CAU setting and saved output do not match");
            var pipeline = Components(prefab, PipelineType).Single();
            var requestedPlatforms = result.platforms ?? new[] { "windows" };
            var enabledPlatforms = new[] { "windows", "quest", "ios" }.Where(p => PlatformEnabled(setting, p));
            if (!new System.Collections.Generic.HashSet<string>(requestedPlatforms).SetEquals(enabledPlatforms))
                throw new InvalidOperationException("CAU enabled platforms differ from the saved request");
            var blueprint = new SerializedObject(pipeline).FindProperty("blueprintId")?.stringValue;
            if (!string.IsNullOrEmpty(result.requested_blueprint_id) && blueprint != result.requested_blueprint_id)
                throw new InvalidOperationException("Update target Blueprint ID changed");
            return (result, prefab, pipeline, root, path, dir);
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
                var platform = ObservedPlatform(progress, setting);
                if (platform == null) return;
                var input = ResolveUpload(setting);
                observed = new ObservedUpload {
                    progress = progress, index = (int)ProgressField(progress, "uploadingAvatarIndex"),
                    errors = ErrorCount(progress), platform = platform, settingPath = input.result.upload_setting_id,
                    requestHash = input.result.request_hash, prefabGuid = input.result.output_prefab_guid,
                    blueprintId = new SerializedObject(input.pipeline).FindProperty("blueprintId")?.stringValue,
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
                    ObservedPlatform(progress, setting) != start.platform || ErrorCount(progress) != start.errors) return;
                var input = ResolveUpload(setting);
                if (input.result.upload_setting_id != start.settingPath || input.result.request_hash != start.requestHash ||
                    input.result.output_prefab_guid != start.prefabGuid ||
                    (!string.IsNullOrEmpty(start.blueprintId) && new SerializedObject(input.pipeline).FindProperty("blueprintId")?.stringValue != start.blueprintId) ||
                    Fingerprint(setting, input.prefab, input.pipeline, true) != start.fingerprint)
                    throw new InvalidOperationException("Upload input changed");
                // CAU assigns the Blueprint ID to the prefab during its upload.
                // Only save the matching asset after checking that other serialized values did not change.
                AssetDatabase.SaveAssetIfDirty(new GUID(input.result.output_prefab_guid));
                WriteUploadEvent(setting, start.platform, CauSource, false, start.dependencies);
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
                // A CAU setting may enable several platforms. Do not auto-select
                // a partially uploaded setting, because CAU could upload an
                // already confirmed platform again. Review that setting manually.
                var settings = catalog.uploads.GroupBy(row => row.selection_id)
                    .Where(group => group.All(row => row.state == "cau_registered"))
                    .Select(group => group.First())
                    .Select(row => {
                        if (!Guid.TryParseExact(row.selection_id, "D", out _) ||
                            row.upload_setting_id != SettingDirectory + "/" + row.selection_id + ".asset")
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

        [MenuItem("Assets/KaihenFactory/Open generated avatar", true)]
        static bool CanOpenAvatar() => Selection.objects.Length == 1 &&
            IsGeneratedSetting(Selection.activeObject as AvatarUploadSetting);

        [MenuItem("Assets/KaihenFactory/Open generated avatar")]
        static void OpenGeneratedAvatar() {
            try {
                var input = ResolveUpload(Selection.activeObject as AvatarUploadSetting);
                if (!AssetDatabase.OpenAsset(input.prefab))
                    throw new InvalidOperationException("Could not open the generated prefab");
            } catch (Exception ex) {
                EditorUtility.DisplayDialog("KaihenFactory", ex.Message, "OK");
            }
        }

        [MenuItem("Assets/KaihenFactory/Record confirmed current platform upload", true)]
        static bool CanRecordUpload() => IsGeneratedSetting(Selection.activeObject as AvatarUploadSetting);

        [MenuItem("Assets/KaihenFactory/Record confirmed current platform upload")]
        static void RecordUpload() {
            try {
                WriteUploadEvent(Selection.activeObject as AvatarUploadSetting, CurrentPlatform(), ManualSource, true);
            } catch (Exception ex) {
                EditorUtility.DisplayDialog("KaihenFactory", ex.Message, "OK");
            }
        }
        static void WriteUploadEvent(AvatarUploadSetting setting, string platform, string source, bool manual, DependencyFile[] before = null) {
            var input = ResolveUpload(setting);
            if (platform == null || !PlatformEnabled(setting, platform))
                throw new InvalidOperationException("Current platform is not enabled in this CAU setting");
            var result = input.result;
            if (EditorUtility.IsDirty(input.prefab) || EditorUtility.IsDirty(input.pipeline) || EditorUtility.IsDirty(setting))
                throw new InvalidOperationException("Save the prefab and setting first");
            var blueprint = new SerializedObject(input.pipeline).FindProperty("blueprintId")?.stringValue;
            if (blueprint == null || !blueprint.StartsWith("avtr_", StringComparison.Ordinal) ||
                !Guid.TryParseExact(blueprint.Substring(5), "D", out _))
                throw new InvalidOperationException("No saved avatar Blueprint ID");
            var hash = FileSha256(Path.Combine(input.root, input.path));
            if (manual && !EditorUtility.DisplayDialog("Record confirmed upload",
                "Have you verified this exact avatar and " + platform + " upload in VRChat Content Manager? This records your confirmation, not a CAU notification.",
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
                occurred_at = DateTime.UtcNow.ToString("O"), source = source, platform = platform
            };
            Directory.CreateDirectory(input.dir);
            var dest = Path.Combine(input.dir, evt.event_id + ".json");
            WriteReceipt(dest, evt);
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

        static void ApplyStandardAdjustments(GameObject root, Job job) {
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
            // marker; optional floor_adjust_offset shifts marker height in meters.
            var floors = Components(root, floor).Concat(Components(root, skeleton)).ToArray();
            if (floors.Length > 1)
                throw new InvalidOperationException("Multiple Floor Adjuster settings");
            Transform floorMarker;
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
                floorMarker = marker.transform;
            } else {
                floorMarker = floors[0].transform;
            }
            if (job != null && job.has_floor_adjust_offset) {
                if (float.IsNaN(job.floor_adjust_offset) || float.IsInfinity(job.floor_adjust_offset) ||
                    job.floor_adjust_offset < -2.0f || job.floor_adjust_offset > 2.0f)
                    throw new InvalidOperationException("floor_adjust_offset out of safe bounds [-2, 2]");
                floorMarker.localPosition += new Vector3(0f, job.floor_adjust_offset, 0f);
                EditorUtility.SetDirty(floorMarker.gameObject);
            }

            // AAO 1.9.20 supports adding TraceAndOptimize with its default configuration.
            // LAC 0.9.0 applies its Balanced preset on Reset when first added.
            RootDefault(root, aao);
            RootDefault(root, lac);
        }

        static Transform ResolveUniqueChild(GameObject scope, string targetPath, bool allowSelf) {
            if (string.IsNullOrWhiteSpace(targetPath))
                throw new InvalidOperationException("Empty modification target path");
            var normalized = targetPath.Replace('\\', '/').Trim('/');
            if (allowSelf && (normalized == "." || string.Equals(normalized, scope.name, StringComparison.Ordinal)))
                return scope.transform;
            var direct = scope.transform.Find(normalized);
            if (direct != null && (allowSelf || direct != scope.transform))
                return direct;
            var matches = scope.GetComponentsInChildren<Transform>(true)
                .Where(t => (allowSelf || t != scope.transform) && string.Equals(t.name, normalized, StringComparison.Ordinal))
                .ToArray();
            if (matches.Length == 0)
                throw new InvalidOperationException($"Modification target not found under '{scope.name}': {targetPath}");
            if (matches.Length > 1)
                throw new InvalidOperationException($"Modification target is ambiguous under '{scope.name}'; specify relative path: {targetPath}");
            return matches[0];
        }

        static Transform ResolveAttachParent(GameObject root, string target) {
            if (string.IsNullOrWhiteSpace(target)) return root.transform;
            if (Enum.TryParse<HumanBodyBones>(target, false, out var bone) && bone != HumanBodyBones.LastBone) {
                var animator = root.GetComponent<Animator>();
                if (animator == null || !animator.isHuman)
                    throw new InvalidOperationException("Humanoid Animator required for bone attachment: " + target);
                var boneTransform = animator.GetBoneTransform(bone);
                if (boneTransform == null)
                    throw new InvalidOperationException("HumanBodyBone not mapped on base avatar: " + target);
                return boneTransform;
            }
            return ResolveUniqueChild(root, target, allowSelf: false);
        }

        static void ApplyRemoveObjects(GameObject scope, IEnumerable<string> targets) {
            if (targets == null) return;
            foreach (var raw in targets) {
                if (string.IsNullOrWhiteSpace(raw)) continue;
                var tr = ResolveUniqueChild(scope, raw, allowSelf: false);
                tr.gameObject.SetActive(false);
                EditorUtility.SetDirty(tr.gameObject);
            }
        }

        static string SanitizeMatName(string name) {
            var chars = (name ?? "Material").Select(c => char.IsLetterOrDigit(c) || c == '_' || c == '-' ? c : '_').ToArray();
            var cleaned = new string(chars).Trim('_');
            return string.IsNullOrEmpty(cleaned) ? "Material" : cleaned;
        }

        static void ApplyOverrides(GameObject root, Job job, List<string> createdAssets) {
            if (job.overrides == null || job.overrides.Length == 0) return;
            var matFolder = MaterialDirectory + "/" + job.selection_id;
            var hasMaterialColor = job.overrides.Any(o => o != null && o.kind == "material_color");
            if (hasMaterialColor && (AssetDatabase.IsValidFolder(matFolder) || Directory.Exists(matFolder)))
                throw new InvalidOperationException("Existing derived materials folder; never overwrite: " + matFolder);

            var cowMaterials = new Dictionary<Material, Material>();
            foreach (var ov in job.overrides) {
                if (ov == null || string.IsNullOrWhiteSpace(ov.kind))
                    throw new InvalidOperationException("Empty override entry");
                if (ov.kind == "toggle") {
                    var tr = ResolveUniqueChild(root, ov.target_path, allowSelf: false);
                    tr.gameObject.SetActive(ov.enabled);
                    EditorUtility.SetDirty(tr.gameObject);
                } else if (ov.kind == "blendshape") {
                    if (string.IsNullOrWhiteSpace(ov.name) || float.IsNaN(ov.value) || float.IsInfinity(ov.value) ||
                        ov.value < 0f || ov.value > 100f)
                        throw new InvalidOperationException("Invalid blendshape override: " + ov.name);
                    SkinnedMeshRenderer smr;
                    if (!string.IsNullOrWhiteSpace(ov.target_path)) {
                        var tr = ResolveUniqueChild(root, ov.target_path, allowSelf: true);
                        smr = tr.GetComponent<SkinnedMeshRenderer>();
                        if (smr == null || smr.sharedMesh == null)
                            throw new InvalidOperationException("Target SkinnedMeshRenderer missing: " + ov.target_path);
                    } else {
                        var candidates = root.GetComponentsInChildren<SkinnedMeshRenderer>(true)
                            .Where(r => r != null && r.sharedMesh != null && r.sharedMesh.GetBlendShapeIndex(ov.name) >= 0)
                            .ToArray();
                        if (candidates.Length != 1)
                            throw new InvalidOperationException(
                                $"BlendShape '{ov.name}' matched {candidates.Length} renderers; specify target_path");
                        smr = candidates[0];
                    }
                    var idx = smr.sharedMesh.GetBlendShapeIndex(ov.name);
                    if (idx < 0)
                        throw new InvalidOperationException($"BlendShape '{ov.name}' missing on '{smr.name}'");
                    smr.SetBlendShapeWeight(idx, ov.value);
                    EditorUtility.SetDirty(smr);
                } else if (ov.kind == "material_color") {
                    if (ov.rgba == null || ov.rgba.Length != 4 ||
                        ov.rgba.Any(c => float.IsNaN(c) || float.IsInfinity(c) || c < 0f || c > 1f))
                        throw new InvalidOperationException("Invalid RGBA color override");
                    var tr = ResolveUniqueChild(root, ov.target_path, allowSelf: true);
                    var renderer = tr.GetComponent<Renderer>();
                    if (renderer == null)
                        throw new InvalidOperationException("Renderer missing on target_path: " + ov.target_path);
                    var shared = renderer.sharedMaterials;
                    if (shared == null || shared.Length == 0)
                        throw new InvalidOperationException("Renderer has no materials: " + ov.target_path);
                    Folder(matFolder);
                    var outMats = new Material[shared.Length];
                    var updated = 0;
                    for (var i = 0; i < shared.Length; i++) {
                        var src = shared[i];
                        if (src == null) { outMats[i] = null; continue; }
                        if (!cowMaterials.TryGetValue(src, out var copy)) {
                            copy = new Material(src) { name = src.name + "_Variant" };
                            var assetPath = AssetDatabase.GenerateUniqueAssetPath(matFolder + "/" + SanitizeMatName(src.name) + "_Variant.mat");
                            AssetDatabase.CreateAsset(copy, assetPath);
                            createdAssets.Add(assetPath);
                            cowMaterials[src] = copy;
                        }
                        var prop = !string.IsNullOrWhiteSpace(ov.name) ? ov.name
                            : (copy.HasProperty("_Color") ? "_Color" : (copy.HasProperty("_BaseColor") ? "_BaseColor" : string.Empty));
                        if (string.IsNullOrEmpty(prop) || !copy.HasProperty(prop))
                            throw new InvalidOperationException($"Shader color property '{ov.name ?? "_Color"}' missing on '{src.name}'");
                        copy.SetColor(prop, new Color(ov.rgba[0], ov.rgba[1], ov.rgba[2], ov.rgba[3]));
                        EditorUtility.SetDirty(copy);
                        outMats[i] = copy;
                        updated++;
                    }
                    if (updated == 0)
                        throw new InvalidOperationException("No non-null materials on renderer: " + ov.target_path);
                    renderer.sharedMaterials = outMats;
                    EditorUtility.SetDirty(renderer);
                } else {
                    throw new InvalidOperationException("Unsupported override kind: " + ov.kind);
                }
            }
            if (createdAssets.Count > 0) AssetDatabase.SaveAssets();
        }

        // Preserve supplied MA/VRCFury configuration. For explicitly compatible
        // humanoid outfits with no author-supplied setup, invoke MA's official tool.
        static void ApplyOutfit(GameObject root, GameObject outfit) {
            var mergers = outfit.GetComponentsInChildren<nadena.dev.modular_avatar.core.ModularAvatarMergeArmature>(true);
            var configured = outfit.GetComponentsInChildren<Component>(true).Any(c => c != null &&
                (c.GetType().Namespace?.StartsWith("nadena.dev.modular_avatar", StringComparison.Ordinal) == true ||
                 c.GetType().Namespace?.StartsWith("VF.", StringComparison.Ordinal) == true ||
                 c.GetType().FullName == "VRCFury"));
            var animator = outfit.GetComponent<Animator>();
            var baseAnimator = root.GetComponent<Animator>();
            if (!configured && animator != null && animator.isHuman &&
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
            foreach (var merger in mergers) {
                var target = merger.mergeTargetObject;
                if (target == null || !target.transform.IsChildOf(root.transform) ||
                    target.transform.IsChildOf(outfit.transform))
                    throw new InvalidOperationException("Outfit armature merge target cannot be resolved");
                var mapping = merger.GetBonesMapping();
                if (mapping == null || mapping.Count == 0)
                    throw new InvalidOperationException("Outfit armature mapping is empty");
            }
        }

        static string FileSha256(string path) {
            using (var stream = File.OpenRead(path))
            using (var sha = System.Security.Cryptography.SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant();
        }

        static void WriteReceipt(string path, object receipt) {
            File.WriteAllText(path + ".tmp", JsonUtility.ToJson(receipt, true));
            File.Move(path + ".tmp", path);
        }

        public static void Run() {
            var data = Path.Combine(Directory.GetParent(Application.dataPath).FullName, "Library/KaihenFactory");
            var job = JsonUtility.FromJson<Job>(File.ReadAllText(Path.Combine(data, "upload-request.json")));
            if (!Guid.TryParseExact(job.selection_id, "D", out _) || !Guid.TryParseExact(job.attempt_id, "D", out _) || job.item_guids == null ||
                string.IsNullOrWhiteSpace(job.avatar_name) || job.platforms == null || job.platforms.Length == 0 ||
                job.platforms.Distinct().Count() != job.platforms.Length ||
                job.platforms.Any(p => p != "windows" && p != "quest" && p != "ios"))
                throw new InvalidOperationException("Incomplete request");
            if (!string.IsNullOrEmpty(job.blueprint_id) && (!job.blueprint_id.StartsWith("avtr_", StringComparison.Ordinal) ||
                !Guid.TryParseExact(job.blueprint_id.Substring(5), "D", out _)))
                throw new InvalidOperationException("Invalid update Blueprint ID");
            var avatar = Prefab(job.avatar_prefab_guid);
            var items = job.item_guids.Select(Prefab).ToArray();
            var descriptors = Components(avatar, DescriptorType);
            var pipelines = Components(avatar, PipelineType);
            if (descriptors.Length != 1 || descriptors[0].gameObject != avatar ||
                pipelines.Length != 1 || pipelines[0].gameObject != avatar)
                throw new InvalidOperationException("Expected one root descriptor and pipeline manager");
            foreach (var item in items)
                if (Components(item, DescriptorType).Length != 0 || Components(item, PipelineType).Length != 0)
                    throw new InvalidOperationException("Outfit contains an avatar descriptor or pipeline manager");
            var output = PrefabDirectory + "/" + job.selection_id + ".prefab";
            var cau = SettingDirectory + "/" + job.selection_id + ".asset";
            foreach (var path in new[] { output, cau })
                if (File.Exists(path) || File.Exists(path + ".meta") || AssetDatabase.LoadMainAssetAtPath(path) != null)
                    throw new InvalidOperationException("Existing output; never overwrite");
            EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
            var instance = (GameObject)PrefabUtility.InstantiatePrefab(avatar);
            var createdAssets = new List<string>();
            var savedOk = false;
            try {
                instance.name = job.avatar_name;
                var manager = Components(instance, PipelineType).Single();
                var serialized = new SerializedObject(manager);
                var blueprint = serialized.FindProperty("blueprintId");
                if (blueprint == null) throw new InvalidOperationException("Blueprint field missing");
                blueprint.stringValue = job.blueprint_id ?? "";
                serialized.ApplyModifiedPropertiesWithoutUndo();
                PrefabUtility.RecordPrefabInstancePropertyModifications(manager);
                ApplyRemoveObjects(instance, job.remove_objects);
                for (var itemIdx = 0; itemIdx < items.Length; itemIdx++) {
                    var item = items[itemIdx];
                    var attachTarget = (job.item_attach_targets != null && itemIdx < job.item_attach_targets.Length)
                        ? job.item_attach_targets[itemIdx] : null;
                    var parentTr = ResolveAttachParent(instance, attachTarget);
                    var outfit = (GameObject)PrefabUtility.InstantiatePrefab(item, parentTr);
                    if (outfit == null) throw new InvalidOperationException("Outfit instantiation failed");
                    outfit.transform.localPosition = item.transform.localPosition;
                    outfit.transform.localRotation = item.transform.localRotation;
                    outfit.transform.localScale = item.transform.localScale;
                    if (job.item_removals != null) {
                        ApplyRemoveObjects(outfit, job.item_removals.Where(r => r != null && r.item_index == itemIdx).Select(r => r.target));
                    }
                    ApplyOutfit(instance, outfit);
                }
                ApplyOverrides(instance, job, createdAssets);
                ApplyStandardAdjustments(instance, job);
                Folder(PrefabDirectory); Folder(SettingDirectory);
                var saved = PrefabUtility.SaveAsPrefabAsset(instance, output, out bool success);
                if (!success || saved == null || PrefabUtility.GetPrefabAssetType(saved) != PrefabAssetType.Variant)
                    throw new InvalidOperationException("Variant save failed; preserve partial output");
                var setting = ScriptableObject.CreateInstance<AvatarUploadSetting>();
                setting.avatarName = job.avatar_name;
                setting.avatarDescriptor = new MaySceneReference(Components(saved, DescriptorType).Single());
                setting.windows.enabled = job.platforms.Contains("windows");
                setting.quest.enabled = job.platforms.Contains("quest");
                setting.ios.enabled = job.platforms.Contains("ios");
                foreach (var platform in new[] { setting.windows, setting.quest, setting.ios }) platform.gitEnabled = false;
                AssetDatabase.CreateAsset(setting, cau);
                AssetDatabase.SaveAssets();
                savedOk = true;
                var result = new Result { selection_id = job.selection_id, request_hash = job.request_hash,
                    attempt_id = job.attempt_id,
                    output_prefab_guid = AssetDatabase.AssetPathToGUID(output), output_prefab_path = output,
                    requested_blueprint_id = job.blueprint_id, platforms = job.platforms,
                    upload_setting_id = cau, state = "cau_registered",
                    output_sha256 = FileSha256(output), output_meta_sha256 = FileSha256(output + ".meta"),
                    setting_sha256 = FileSha256(cau), setting_meta_sha256 = FileSha256(cau + ".meta") };
                var target = Path.Combine(data, "batch-result.json");
                WriteReceipt(target, result);
            } finally {
                if (!savedOk) {
                    foreach (var assetPath in createdAssets) AssetDatabase.DeleteAsset(assetPath);
                    if (createdAssets.Count > 0) AssetDatabase.SaveAssets();
                }
                UnityEngine.Object.DestroyImmediate(instance);
            }
        }
    }
}
