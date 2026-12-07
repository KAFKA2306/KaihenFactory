using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Collections;
using System.Collections.Generic;
using System.Text;
using System.Text.RegularExpressions;
using UnityEditor;
using UnityEditor.Animations;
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
        [Serializable] public class DependencyFile {
            public string path, sha256;
        }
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
        [Serializable] public class ItemFitSpec {
            public int item_index;
            public string fit_mode, source_character, target_character, profile_id;
        }
        [Serializable] public class Job {
            public string selection_id, request_hash, avatar_name, avatar_prefab_guid, attempt_id, blueprint_id;
            public string fit_mode, source_character, target_character, profile_id;
            public string visibility;
            public bool public_confirmed;
            public string[] item_guids, platforms, remove_objects, item_attach_targets;
            public ItemRemoval[] item_removals;
            public ItemFitSpec[] item_fits;
            public OverrideSpec[] overrides;
            public bool has_floor_adjust_offset;
            public float floor_adjust_offset;
        }
        [Serializable] public class Result {
            public string selection_id, request_hash, output_prefab_guid, output_prefab_path, upload_setting_id, state, attempt_id;
            public string output_sha256, output_meta_sha256, setting_sha256, setting_meta_sha256;
            public string requested_blueprint_id, requested_visibility, visibility_note;
            public string fit_mode, source_character, target_character, profile_id;
            public string mochifitter_stage1_config, mochifitter_stage2_config;
            public string[] converted_outfit_prefab_paths, converted_outfit_prefab_guids;
            public string[] platforms;
            public string scale_compensation;
            public float retarget_max_pos_delta, retarget_max_rot_delta;
            public bool sdk_autofix_applied;
            public string preview_status, preview_reason;
            public string[] preview_paths;
            public string[] validation_warnings, validation_errors;
            public DependencyFile[] dependencies;
        }
        [Serializable] sealed class InspectTarget {
            public string cache_key, source_kind, package_sha256, prefab_guid, prefab_path, asset_path, preview_output_path;
            public bool need_preview;
        }
        [Serializable] sealed class InspectRequest {
            public InspectTarget[] targets;
        }
        [Serializable] sealed class InspectItemResult {
            public string cache_key, source_kind, package_sha256, prefab_guid, prefab_path, prefab_asset_type;
            public bool has_avatar_descriptor, has_pipeline_manager, has_animator, is_humanoid;
            public bool has_skinned_mesh, has_mesh_renderer, has_modular_avatar, has_vrcfury, preview_png;
            public int missing_scripts;
            public string preview_source, preview_reason, error;
            public string[] source_prefab_chain, nested_prefabs, blendshapes, materials, attachable_paths;
        }
        [Serializable] sealed class InspectResult {
            public InspectItemResult[] items;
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
                    if (path.StartsWith("Assets/", StringComparison.Ordinal)) {
                        var dirty = AssetDatabase.LoadAllAssetsAtPath(path).FirstOrDefault(obj =>
                            obj != null && EditorUtility.IsDirty(obj) &&
                            (obj.hideFlags & HideFlags.DontSave) == 0 &&
                            !AssetDatabase.IsForeignAsset(obj));
                        if (dirty != null)
                            throw new InvalidOperationException("Unsaved dependency: " + path + " (" + dirty.GetType().Name + ")");
                    }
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

        static Material CreateMaterialVariant(
            Material src, string matFolder, Dictionary<Material, Material> cowMaterials,
            List<string> createdAssets, string suffix = "_Variant") {
            if (cowMaterials.TryGetValue(src, out var existing)) return existing;
            Folder(matFolder);
            var copy = new Material(src) { name = (string.IsNullOrEmpty(src.name) ? "Material" : src.name) + suffix };
            var assetPath = AssetDatabase.GenerateUniqueAssetPath(
                matFolder + "/" + SanitizeMatName(src.name) + suffix + ".mat");
            AssetDatabase.CreateAsset(copy, assetPath);
            createdAssets.Add(assetPath);
            cowMaterials[src] = copy;
            return copy;
        }

        static void ApplyOverrides(GameObject root, Job job, Dictionary<Material, Material> cowMaterials, List<string> createdAssets) {
            if (job.overrides == null || job.overrides.Length == 0) return;
            var matFolder = MaterialDirectory + "/" + job.selection_id;
            if (job.overrides.Any(o => o != null && o.kind == "material_color") &&
                (AssetDatabase.IsValidFolder(matFolder) || Directory.Exists(matFolder)))
                throw new InvalidOperationException("Existing derived materials folder; never overwrite: " + matFolder);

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
                    var outMats = new Material[shared.Length];
                    var updated = 0;
                    for (var i = 0; i < shared.Length; i++) {
                        var src = shared[i];
                        if (src == null) { outMats[i] = null; continue; }
                        var copy = CreateMaterialVariant(src, matFolder, cowMaterials, createdAssets);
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

        static Type FindTypeInLoadedAssemblies(string nameOrFullName) {
            foreach (var asm in AppDomain.CurrentDomain.GetAssemblies()) {
                var t = asm.GetType(nameOrFullName, false);
                if (t != null) return t;
                try {
                    foreach (var cand in asm.GetTypes()) {
                        if (cand.FullName == nameOrFullName || cand.Name == nameOrFullName) return cand;
                    }
                } catch (ReflectionTypeLoadException) { }
            }
            return null;
        }

        static string ApplyScaleCompensation(GameObject root, IEnumerable<GameObject> attachedItems, List<string> warnings) {
            var rootScale = root.transform.localScale;
            var armTr = root.transform.Find("Armature");
            var armScale = armTr != null ? armTr.localScale : Vector3.one;
            var effective = Vector3.Scale(rootScale, armScale);
            if (Mathf.Abs(effective.x - 1f) <= 0.01f ||
                Mathf.Abs(effective.x - effective.y) >= 0.005f ||
                Mathf.Abs(effective.x - effective.z) >= 0.005f ||
                effective.x <= 0.01f) {
                return "unit_scale";
            }
            var inv = 1.0f / effective.x;
            var hasMaScale = root.GetComponentsInChildren<Component>(true)
                .Any(c => c != null && (c.GetType().Name == "ModularAvatarScaleAdjuster" || c.GetType().Name == "ModularAvatarMergeArmature"));
            var compensated = 0;
            if (!hasMaScale) {
                foreach (var item in attachedItems) {
                    if (item == null) continue;
                    item.transform.localScale = Vector3.Scale(item.transform.localScale, Vector3.one * inv);
                    EditorUtility.SetDirty(item.transform);
                    compensated++;
                }
            } else {
                warnings.Add($"Non-unit base scale ({effective.x:F3}) detected with Modular Avatar; keeping MA scale control.");
            }
            return $"baseScale={effective.x:F4} inv={inv:F4} ma={hasMaScale} compensated={compensated}";
        }

        static void SyncCompatibleNativeBodyBlendshapes(
            GameObject root, GameObject outfit, OverrideSpec[] overrides, List<string> warnings) {
            if (outfit == null) return;
            var bodySmr = root.GetComponentsInChildren<SkinnedMeshRenderer>(true)
                .FirstOrDefault(r => r != null && r.sharedMesh != null && !r.transform.IsChildOf(outfit.transform) &&
                    (r.name.IndexOf("body", StringComparison.OrdinalIgnoreCase) >= 0 ||
                     r.sharedMesh.GetBlendShapeIndex("(Wear bra)Breasts_Big") >= 0));
            if (bodySmr == null || bodySmr.sharedMesh == null) return;

            var explicitShapes = new HashSet<string>(StringComparer.Ordinal);
            if (overrides != null) {
                foreach (var ov in overrides) {
                    if (ov != null && ov.kind == "blendshape" && !string.IsNullOrWhiteSpace(ov.name))
                        explicitShapes.Add(ov.name);
                }
            }

            var hasOutfitVariants = false;
            var outfitSupportsBig = false;
            foreach (var smr in outfit.GetComponentsInChildren<SkinnedMeshRenderer>(true)) {
                if (smr == null || smr.sharedMesh == null) continue;
                var m = smr.sharedMesh;
                if (m.GetBlendShapeIndex("(Wear bra)Breasts_Big") >= 0 || m.GetBlendShapeIndex("(Wear bra)Breasts_Cow") >= 0)
                    outfitSupportsBig = true;
                if (m.GetBlendShapeIndex("(Wear bra)Breasts_Normal") >= 0 || m.GetBlendShapeIndex("(No bra)Breasts_Small") >= 0 ||
                    m.GetBlendShapeIndex("Breasts_Flat") >= 0)
                    hasOutfitVariants = true;
            }
            var shapeChangerNames = new HashSet<string>(StringComparer.Ordinal);
            var hasNoBraSync = false;
            foreach (var mb in outfit.GetComponentsInChildren<MonoBehaviour>(true)) {
                if (mb == null) continue;
                var tn = mb.GetType().Name;
                if (tn == "ModularAvatarBlendshapeSync") {
                    var prop = new SerializedObject(mb).FindProperty("Bindings");
                    if (prop != null && prop.isArray) {
                        for (var i = 0; i < prop.arraySize; i++) {
                            var nm = prop.GetArrayElementAtIndex(i).FindPropertyRelative("LocalBlendshape")?.stringValue ?? "";
                            if (nm.Contains("(No bra)Breasts_Cow") || nm.Contains("(No bra)Nipple_ON")) hasNoBraSync = true;
                        }
                    }
                } else if (tn == "ModularAvatarShapeChanger") {
                    var prop = new SerializedObject(mb).FindProperty("Shapes");
                    if (prop != null && prop.isArray) {
                        for (var i = 0; i < prop.arraySize; i++) {
                            var nm = prop.GetArrayElementAtIndex(i)?.FindPropertyRelative("ShapeName")?.stringValue;
                            if (!string.IsNullOrWhiteSpace(nm)) shapeChangerNames.Add(nm);
                        }
                    }
                }
            }
            if (hasNoBraSync) return;
            var applied = new List<string>();
            void ApplyIfUnset(string name, float val, bool above) {
                if (explicitShapes.Contains(name)) return;
                var idx = bodySmr.sharedMesh.GetBlendShapeIndex(name);
                if (idx < 0) return;
                var cur = bodySmr.GetBlendShapeWeight(idx);
                if (above ? cur <= val + 0.01f : cur >= val - 0.01f) return;
                bodySmr.SetBlendShapeWeight(idx, val);
                applied.Add($"{name}={val}");
            }
            var hasShrink = shapeChangerNames.Contains("Shrink_Spine_1") || shapeChangerNames.Contains("Shrink_Spine_2") ||
                shapeChangerNames.Contains("Shrink_Upper_arm") || shapeChangerNames.Contains("Shrink_Hip");
            if (!outfitSupportsBig && (hasOutfitVariants || hasShrink)) {
                ApplyIfUnset("(Wear bra)Breasts_Big", 0f, true);
                ApplyIfUnset("(Wear bra)Breasts_Cow", 0f, true);
                ApplyIfUnset("(Wear bra)Nipple_ON", 0f, true);
                if (shapeChangerNames.Contains("Shrink_Upper_arm") && !shapeChangerNames.Contains("Shrink_Shoulder") &&
                    !shapeChangerNames.Contains("Shrink_Chest_1"))
                    ApplyIfUnset("Shrink_Shoulder", 25f, false);
                if (shapeChangerNames.Contains("Shrink_Hip") && !shapeChangerNames.Contains("Shrink_Upper_leg_1") &&
                    !shapeChangerNames.Contains("Thigh_small"))
                    ApplyIfUnset("Thigh_small", 100f, false);
            }
            if (applied.Count > 0) {
                EditorUtility.SetDirty(bodySmr);
                warnings.Add($"Auto-aligned '{bodySmr.name}' blendshapes: " + string.Join(", ", applied));
            }
        }

        static bool IsHelperRenderer(Renderer r) {
            if (r == null) return false;
            var go = r.gameObject;
            if (go.CompareTag("EditorOnly") || r.GetComponent<Collider>() != null) return true;
            var nm = go.name ?? "";
            return nm.IndexOf("helper", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   nm.IndexOf("gizmo", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   nm.IndexOf("collider", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   nm.IndexOf("proxy", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   nm.IndexOf("anchor", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   nm.IndexOf("dummy", StringComparison.OrdinalIgnoreCase) >= 0;
        }

        static Material EnsureHelperInvisibleMaterial(string matFolder, List<string> createdAssets) {
            Folder(matFolder);
            var matPath = matFolder + "/Kaihen_HelperInvisible.mat";
            var existing = AssetDatabase.LoadAssetAtPath<Material>(matPath);
            if (existing != null) return existing;
            var shader = Shader.Find("Standard") ?? Shader.Find("Unlit/Transparent");
            if (shader == null) return null;
            var mat = new Material(shader) { name = "Kaihen_HelperInvisible" };
            if (mat.HasProperty("_Mode")) mat.SetFloat("_Mode", 3f);
            if (mat.HasProperty("_Color")) mat.SetColor("_Color", new Color(1f, 1f, 1f, 0f));
            mat.renderQueue = 3000;
            AssetDatabase.CreateAsset(mat, matPath);
            createdAssets.Add(matPath);
            return mat;
        }

        static void RepairMaterialsOnInstance(
            GameObject root, Job job, Dictionary<Material, Material> cowMaterials,
            List<string> createdAssets, List<string> warnings) {
            var matFolder = MaterialDirectory + "/" + job.selection_id;
            var standaloneCreated = 0;
            var helperFilled = 0;
            Material helperMat = null;
            foreach (var r in root.GetComponentsInChildren<Renderer>(true)) {
                if (r == null) continue;
                var shared = r.sharedMaterials;
                if (shared == null || shared.Length == 0) continue;
                var changed = false;
                var outMats = (Material[])shared.Clone();
                for (var i = 0; i < outMats.Length; i++) {
                    var m = outMats[i];
                    if (m == null) {
                        if (r is MeshRenderer && IsHelperRenderer(r)) {
                            helperMat ??= EnsureHelperInvisibleMaterial(matFolder, createdAssets);
                            if (helperMat != null) {
                                outMats[i] = helperMat;
                                helperFilled++;
                                changed = true;
                            }
                        } else {
                            warnings.Add($"Null material slot #{i} on visible renderer '{r.name}'.");
                        }
                        continue;
                    }
                    var ap = AssetDatabase.GetAssetPath(m);
                    var isBuiltin = !string.IsNullOrEmpty(ap) && (
                        ap.StartsWith("Resources/unity_builtin_extra", StringComparison.Ordinal) ||
                        ap.StartsWith("Library/unity default resources", StringComparison.Ordinal));
                    if (!isBuiltin && (string.IsNullOrEmpty(ap) || AssetDatabase.IsSubAsset(m) ||
                                       !ap.EndsWith(".mat", StringComparison.OrdinalIgnoreCase))) {
                        outMats[i] = CreateMaterialVariant(m, matFolder, cowMaterials, createdAssets, "_Extracted");
                        standaloneCreated++;
                        changed = true;
                    }
                }
                if (changed) {
                    r.sharedMaterials = outMats;
                    EditorUtility.SetDirty(r);
                }
            }
            if (standaloneCreated > 0 || helperFilled > 0) {
                warnings.Add($"Material repair: extracted={standaloneCreated}, helperNullFilled={helperFilled}");
                AssetDatabase.SaveAssets();
            }
        }

        static void CountWriteDefaults(AnimatorStateMachine sm, ref int wdOn, ref int wdOff) {
            if (sm == null) return;
            foreach (var s in sm.states) {
                if (s.state == null) continue;
                if (s.state.writeDefaultValues) wdOn++; else wdOff++;
            }
            foreach (var sub in sm.stateMachines) CountWriteDefaults(sub.stateMachine, ref wdOn, ref wdOff);
        }

        static int ComputeExpressionParameterCost(UnityEngine.Object expObj, HashSet<string> definedNames) {
            var so = new SerializedObject(expObj);
            var paramsProp = so.FindProperty("parameters");
            var fallback = 0;
            if (paramsProp != null && paramsProp.isArray) {
                for (var i = 0; i < paramsProp.arraySize; i++) {
                    var el = paramsProp.GetArrayElementAtIndex(i);
                    var nm = el.FindPropertyRelative("name")?.stringValue;
                    if (!string.IsNullOrEmpty(nm)) definedNames.Add(nm);
                    var synced = el.FindPropertyRelative("networkSynced")?.boolValue ?? true;
                    if (!synced || string.IsNullOrEmpty(nm)) continue;
                    var vt = el.FindPropertyRelative("valueType")?.intValue ?? 0;
                    fallback += vt == 2 ? 1 : 8;
                }
            }
            var calc = expObj.GetType().GetMethod("CalcTotalCost", BindingFlags.Public | BindingFlags.Instance);
            if (calc != null && calc.ReturnType == typeof(int) && calc.GetParameters().Length == 0) {
                try { return (int)calc.Invoke(expObj, null); } catch { }
            }
            return fallback;
        }

        static void ValidateRigAndGimmicks(
            GameObject root, Job job, GameObject[] attachedItems,
            List<string> warnings, List<string> errors, out float maxPosDelta, out float maxRotDelta) {
            maxPosDelta = 0f;
            maxRotDelta = 0f;
            if (string.Equals(job.fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase) && attachedItems.Length > 0) {
                var baseBones = new Dictionary<string, Transform>(StringComparer.OrdinalIgnoreCase);
                foreach (var tr in root.GetComponentsInChildren<Transform>(true)) {
                    if (tr == null || attachedItems.Any(it => it != null && tr.IsChildOf(it.transform))) continue;
                    var n = Regex.Replace(tr.name ?? "", @"[\s._-]+", "").ToLowerInvariant();
                    if (!string.IsNullOrEmpty(n) && !baseBones.ContainsKey(n)) baseBones[n] = tr;
                }
                foreach (var it in attachedItems) {
                    if (it == null) continue;
                    foreach (var smr in it.GetComponentsInChildren<SkinnedMeshRenderer>(true)) {
                        if (smr == null || smr.bones == null) continue;
                        foreach (var b in smr.bones) {
                            if (b == null) continue;
                            var n = Regex.Replace(b.name ?? "", @"[\s._-]+", "").ToLowerInvariant();
                            if (!baseBones.TryGetValue(n, out var ab)) continue;
                            maxPosDelta = Mathf.Max(maxPosDelta, Vector3.Distance(b.position, ab.position));
                            maxRotDelta = Mathf.Max(maxRotDelta, Quaternion.Angle(b.rotation, ab.rotation));
                        }
                    }
                }
                if (maxPosDelta > 0.35f || maxRotDelta > 45.0f) {
                    warnings.Add($"MochiFitter bone delta large: maxPos={maxPosDelta:F3}m maxRot={maxRotDelta:F1}deg");
                }
            }

            var allComponents = root.GetComponentsInChildren<Component>(true).Where(c => c != null).ToList();
            var faceEmoLaunchers = allComponents.Where(c => c.GetType().Name == "FaceEmoLauncherComponent").ToList();
            if (faceEmoLaunchers.Count > 1) {
                var kept = faceEmoLaunchers.FirstOrDefault(c => !attachedItems.Any(it => it != null && c.transform.IsChildOf(it.transform)))
                    ?? faceEmoLaunchers[0];
                foreach (var extra in faceEmoLaunchers) {
                    if (extra == null || extra == kept) continue;
                    if (extra.gameObject != root) {
                        extra.gameObject.SetActive(false);
                        warnings.Add($"Deactivated duplicate FaceEmoLauncherComponent object '{extra.gameObject.name}'");
                    } else if (extra is Behaviour b && b.enabled) {
                        b.enabled = false;
                        warnings.Add($"Disabled duplicate FaceEmoLauncherComponent on '{extra.gameObject.name}'");
                    }
                }
            }

            var descriptor = allComponents.FirstOrDefault(c => c.GetType().FullName == DescriptorType);
            if (descriptor != null) {
                var so = new SerializedObject(descriptor);
                var baseLayers = so.FindProperty("baseAnimationLayers");
                if (baseLayers != null && baseLayers.isArray) {
                    for (var i = 0; i < baseLayers.arraySize; i++) {
                        var layerProp = baseLayers.GetArrayElementAtIndex(i);
                        if (layerProp.FindPropertyRelative("type")?.intValue != 5) continue;
                        if (layerProp.FindPropertyRelative("animatorController")?.objectReferenceValue is AnimatorController fx) {
                            var wdOn = 0; var wdOff = 0; var emLayers = 0;
                            foreach (var l in fx.layers) {
                                if (l.name != null && l.name.IndexOf("EM_EMOTE_PATTERN", StringComparison.OrdinalIgnoreCase) >= 0) emLayers++;
                                CountWriteDefaults(l.stateMachine, ref wdOn, ref wdOff);
                            }
                            if (wdOn > 0 && wdOff > 0)
                                warnings.Add($"FX Controller '{fx.name}' mixes Write Defaults (ON={wdOn}, OFF={wdOff})");
                            if (emLayers > 1)
                                errors.Add($"FX Controller '{fx.name}' has duplicate EM_EMOTE_PATTERN layers ({emLayers})");
                        }
                    }
                }
                var expParams = so.FindProperty("expressionParameters")?.objectReferenceValue;
                var definedNames = new HashSet<string>(StringComparer.Ordinal);
                if (expParams != null) {
                    var cost = ComputeExpressionParameterCost(expParams, definedNames);
                    if (cost > 256)
                        errors.Add($"VRCExpressionParameters cost {cost} exceeds 256-bit VRChat limit");
                }
                var expMenu = so.FindProperty("expressionsMenu")?.objectReferenceValue;
                if (expMenu != null) {
                    var controlsProp = new SerializedObject(expMenu).FindProperty("controls");
                    if (controlsProp != null && controlsProp.isArray) {
                        if (controlsProp.arraySize > 8)
                            errors.Add($"VRCExpressionsMenu root controls ({controlsProp.arraySize}) exceeds max 8");
                        if (definedNames.Count > 0) {
                            for (var i = 0; i < controlsProp.arraySize; i++) {
                                var pName = controlsProp.GetArrayElementAtIndex(i).FindPropertyRelative("parameter.name")?.stringValue;
                                if (!string.IsNullOrEmpty(pName) && !definedNames.Contains(pName))
                                    warnings.Add($"ExpressionsMenu control references undefined parameter '{pName}'");
                            }
                        }
                    }
                }
            }
        }

        static bool TryRunSdkValidationAndAutoFix(GameObject target, List<string> warnings, List<string> errors) {
            var applied = false;
            try {
                var panelType = FindTypeInLoadedAssemblies("VRCSdkControlPanel");
                var builderType = FindTypeInLoadedAssemblies("VRCSdkControlPanelAvatarBuilder");
                if (panelType == null || builderType == null) return false;
                var panelWindow = panelType.GetField("window", BindingFlags.Public | BindingFlags.Static)?.GetValue(null);
                if (panelWindow == null) {
                    warnings.Add("SDK Control Panel closed in batchmode; skipped GUI SDK AutoFix.");
                    return false;
                }
                var apiType = FindTypeInLoadedAssemblies("VRC.SDK3A.Editor.IVRCSdkAvatarBuilderApi");
                var avatarDesc = Components(target, DescriptorType).FirstOrDefault();
                if (apiType == null || avatarDesc == null) return false;
                var tryGetBuilder = panelType.GetMethods(BindingFlags.Public | BindingFlags.Static)
                    .FirstOrDefault(m => m.Name == "TryGetBuilder" && m.IsGenericMethodDefinition);
                if (tryGetBuilder == null) return false;
                var gm = tryGetBuilder.MakeGenericMethod(apiType);
                var args = new object[] { null };
                if (!(bool)gm.Invoke(null, args) || args[0] == null) {
                    warnings.Add("SDK AvatarBuilder not logged in or active; skipped GUI SDK AutoFix.");
                    return false;
                }
                var builder = args[0];
                var onGuiCheck = builderType.GetMethod("OnGUIAvatarCheck", BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance);
                var getIssues = panelType.GetMethod("GetGuiErrorsOrIssuesForItem", BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance);
                if (onGuiCheck == null || getIssues == null) return false;
                panelType.GetMethod("ResetIssues", BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance)?.Invoke(panelWindow, null);
                onGuiCheck.Invoke(builder, new object[] { avatarDesc });
                var list = getIssues.Invoke(panelWindow, new object[] { avatarDesc }) as IEnumerable;
                if (list != null) {
                    foreach (var issue in list.Cast<object>().ToList()) {
                        var fixAction = issue.GetType().GetField("fixThisIssue", BindingFlags.Public | BindingFlags.Instance)?.GetValue(issue) as Action;
                        if (fixAction != null) { fixAction.Invoke(); applied = true; }
                    }
                    panelType.GetMethod("ResetIssues", BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance)?.Invoke(panelWindow, null);
                    onGuiCheck.Invoke(builder, new object[] { avatarDesc });
                }
                var remaining = getIssues.Invoke(panelWindow, new object[] { avatarDesc }) as IEnumerable;
                if (remaining != null) {
                    foreach (var issue in remaining) {
                        var text = issue.GetType().GetField("issueText", BindingFlags.Public | BindingFlags.Instance)?.GetValue(issue) as string;
                        if (!string.IsNullOrWhiteSpace(text)) warnings.Add("SDK check: " + text);
                    }
                }
            } catch (Exception ex) {
                warnings.Add("SDK reflection skipped: " + ex.GetType().Name);
            }
            return applied;
        }

        static void PrepareQuestAndIosSettings(GameObject root, Job job, List<string> warnings) {
            var wantMobile = job.platforms.Contains("quest") || job.platforms.Contains("ios");
            if (!wantMobile) return;
            var ptsType = FindTypeInLoadedAssemblies("KRT.VRCQuestTools.Components.PlatformTargetSettings");
            if (ptsType != null && root.GetComponent(ptsType) == null) {
                var comp = root.AddComponent(ptsType);
                var btEnum = FindTypeInLoadedAssemblies("KRT.VRCQuestTools.Models.BuildTarget");
                if (comp != null && btEnum != null) {
                    var targetVal = job.platforms.Contains("windows") ? "Auto" : "Android";
                    try {
                        var parsed = Enum.Parse(btEnum, targetVal);
                        ptsType.GetField("buildTarget", BindingFlags.Public | BindingFlags.Instance)?.SetValue(comp, parsed);
                    } catch { }
                    EditorUtility.SetDirty(comp);
                }
                warnings.Add("Attached VRCQuestTools PlatformTargetSettings for multi-platform builds.");
            }
            var hasConverter = FindTypeInLoadedAssemblies("KRT.VRCQuestTools.Components.AvatarConverterSettings") is Type acsType
                && root.GetComponent(acsType) != null;
            if (!hasConverter) {
                warnings.Add("Mobile build selected without VQT AvatarConverterSettings; verify shaders/Quest limits in Unity.");
            }
        }

        static string FileSha256(string path) {
            using (var stream = File.OpenRead(path))
            using (var sha = System.Security.Cryptography.SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant();
        }

        static void WriteReceipt(string path, object receipt) {
            File.WriteAllText(path + ".tmp", JsonUtility.ToJson(receipt, true));
            if (File.Exists(path)) File.Delete(path);
            File.Move(path + ".tmp", path);
        }

        static string NormalizeInspectPath(string path, string sourceKind) {
            if (string.IsNullOrEmpty(path)) return path;
            const string prefix = "Assets/__KaihenInspect__/";
            if (sourceKind == "booth_package" && path.StartsWith(prefix, StringComparison.Ordinal)) {
                var rest = path.Substring(prefix.Length);
                var slash = rest.IndexOf('/');
                if (slash >= 0 && slash + 1 < rest.Length) return "Assets/" + rest.Substring(slash + 1);
            }
            return path;
        }

        static Texture2D MakeReadableTexture(Texture src) {
            if (src == null || src.width <= 0 || src.height <= 0) return null;
            var rt = RenderTexture.GetTemporary(src.width, src.height, 0, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB);
            var prev = RenderTexture.active;
            try {
                Graphics.Blit(src, rt);
                RenderTexture.active = rt;
                var tex = new Texture2D(src.width, src.height, TextureFormat.RGBA32, false);
                tex.ReadPixels(new Rect(0, 0, src.width, src.height), 0, 0);
                tex.Apply(false, false);
                return tex;
            } finally {
                RenderTexture.active = prev;
                RenderTexture.ReleaseTemporary(rt);
            }
        }

        static bool TextureHasVisibleContent(Texture2D tex) {
            if (tex == null) return false;
            var pixels = tex.GetPixels32();
            if (pixels.Length == 0) return false;
            var first = pixels[0];
            for (var i = 1; i < pixels.Length; i += 7) {
                var p = pixels[i];
                if (p.a > 8 && (Math.Abs(p.r - first.r) > 6 || Math.Abs(p.g - first.g) > 6 || Math.Abs(p.b - first.b) > 6))
                    return true;
            }
            return false;
        }

        static bool RenderUtilitySnapshot(
            GameObject prefab, string outPath, int size, Vector3 viewDir, float distanceScale, bool focusLowerFeet) {
            PreviewRenderUtility util = null;
            GameObject clone = null;
            try {
                util = new PreviewRenderUtility();
                util.cameraFieldOfView = 30f;
                util.camera.backgroundColor = new Color(0.937f, 0.925f, 0.894f, 1f);
                util.camera.clearFlags = CameraClearFlags.SolidColor;
                util.camera.nearClipPlane = 0.01f;
                util.camera.farClipPlane = 100f;
                util.lights[0].intensity = 1.15f;
                util.lights[0].transform.rotation = Quaternion.Euler(35f, 145f, 0f);
                util.lights[1].intensity = 0.55f;
                util.lights[1].transform.rotation = Quaternion.Euler(340f, 35f, 0f);
                clone = util.InstantiatePrefabInScene(prefab);
                if (clone == null) return false;
                var bounds = new Bounds(clone.transform.position, Vector3.zero);
                var hasBounds = false;
                foreach (var r in clone.GetComponentsInChildren<Renderer>(true)) {
                    if (r == null) continue;
                    var rb = r.bounds;
                    if (rb.size.sqrMagnitude <= 1e-6f) continue;
                    if (!hasBounds) { bounds = rb; hasBounds = true; } else bounds.Encapsulate(rb);
                }
                if (!hasBounds) bounds = new Bounds(clone.transform.position, Vector3.one * 0.5f);
                var focusPoint = bounds.center;
                var extent = Math.Max(bounds.extents.magnitude, 0.1f);
                if (focusLowerFeet) {
                    var footY = bounds.min.y + Math.Min(bounds.size.y * 0.18f, 0.28f);
                    focusPoint = new Vector3(bounds.center.x, footY, bounds.center.z);
                    extent = Math.Max(bounds.extents.x, Math.Max(bounds.extents.z, Math.Min(bounds.size.y * 0.24f, 0.35f)));
                }
                var dist = extent / Mathf.Sin(util.cameraFieldOfView * 0.5f * Mathf.Deg2Rad) * distanceScale;
                util.camera.transform.position = focusPoint + viewDir.normalized * dist;
                util.camera.transform.LookAt(focusPoint);
                util.BeginStaticPreview(new Rect(0, 0, size, size));
                util.camera.Render();
                var captured = util.EndStaticPreview();
                if (captured == null) return false;
                var readable = MakeReadableTexture(captured);
                UnityEngine.Object.DestroyImmediate(captured);
                if (readable == null) return false;
                try {
                    if (!TextureHasVisibleContent(readable)) return false;
                    Directory.CreateDirectory(Path.GetDirectoryName(outPath));
                    File.WriteAllBytes(outPath + ".tmp", readable.EncodeToPNG());
                    if (File.Exists(outPath)) File.Delete(outPath);
                    File.Move(outPath + ".tmp", outPath);
                    return true;
                } finally {
                    UnityEngine.Object.DestroyImmediate(readable);
                }
            } catch {
                return false;
            } finally {
                if (clone != null) UnityEngine.Object.DestroyImmediate(clone);
                if (util != null) util.Cleanup();
            }
        }

        static bool TryRenderPreviewUtility(GameObject prefab, string outPath) =>
            RenderUtilitySnapshot(prefab, outPath, 256, new Vector3(0.32f, 0.22f, 1.0f), 1.15f, focusLowerFeet: false);

        static void RenderMultiAnglePreviews(
            GameObject prefab, string selectionId, string projectRoot,
            out string[] relPaths, out string status, out string reason) {
            if (SystemInfo.graphicsDeviceType == UnityEngine.Rendering.GraphicsDeviceType.Null) {
                relPaths = Array.Empty<string>();
                status = "skipped";
                reason = "ヘッドレス環境（GPU無効）のためUnityプレビュー画像を生成しませんでした";
                return;
            }
            var angles = new[] {
                ("front.png", new Vector3(0.0f, 0.08f, 1.0f), 1.12f, false),
                ("diagonal.png", new Vector3(0.55f, 0.14f, 0.85f), 1.12f, false),
                ("back.png", new Vector3(0.0f, 0.10f, -1.0f), 1.12f, false),
                ("feet.png", new Vector3(0.42f, 0.18f, 0.92f), 1.35f, true),
            };
            var rendered = new List<string>(angles.Length);
            var previewDirRel = ".kaihenfactory/previews/" + selectionId;
            foreach (var (fileName, dir, distScale, feet) in angles) {
                var rel = previewDirRel + "/" + fileName;
                var abs = Path.Combine(projectRoot, rel);
                if (RenderUtilitySnapshot(prefab, abs, 512, dir, distScale, feet))
                    rendered.Add(rel);
            }
            relPaths = rendered.ToArray();
            if (rendered.Count == angles.Length) {
                status = "rendered";
                reason = "";
            } else if (rendered.Count > 0) {
                status = "partial";
                reason = $"一部アングルのみ生成 ({rendered.Count}/{angles.Length})";
            } else {
                status = "skipped";
                reason = "プレビュー画像を生成できませんでした（描画対象なし）";
            }
        }

        static void RenderPrefabPreview(GameObject prefab, string assetPath, string outPath, out bool ok, out string source, out string reason) {
            ok = false;
            source = "none";
            reason = "";
            var hasRenderable = prefab.GetComponentsInChildren<Renderer>(true).Any(r =>
                r != null && ((r is SkinnedMeshRenderer smr && smr.sharedMesh != null) ||
                              (r is MeshRenderer && r.GetComponent<MeshFilter>()?.sharedMesh != null)));
            if (!hasRenderable) {
                reason = "描画可能なMeshがない構成用Prefabです";
                return;
            }
            if (SystemInfo.graphicsDeviceType == UnityEngine.Rendering.GraphicsDeviceType.Null) {
                reason = "ヘッドレス環境（GPU無効）のためUnity Previewを生成できません";
                return;
            }
            AssetPreview.SetPreviewTextureCacheSize(256);
            Texture2D tex = AssetPreview.GetAssetPreview(prefab);
            if (tex == null) {
                var deadline = DateTime.UtcNow.AddSeconds(2.5);
                while (tex == null && AssetPreview.IsLoadingAssetPreview(prefab.GetInstanceID()) && DateTime.UtcNow < deadline) {
                    System.Threading.Thread.Sleep(50);
                    tex = AssetPreview.GetAssetPreview(prefab);
                }
            }
            if (tex != null) {
                var readable = MakeReadableTexture(tex);
                if (readable != null) {
                    try {
                        if (TextureHasVisibleContent(readable)) {
                            Directory.CreateDirectory(Path.GetDirectoryName(outPath));
                            File.WriteAllBytes(outPath + ".tmp", readable.EncodeToPNG());
                            if (File.Exists(outPath)) File.Delete(outPath);
                            File.Move(outPath + ".tmp", outPath);
                            ok = true;
                            source = "unity_asset_preview";
                            return;
                        }
                    } finally {
                        UnityEngine.Object.DestroyImmediate(readable);
                    }
                }
            }
            if (TryRenderPreviewUtility(prefab, outPath)) {
                ok = true;
                source = "unity_asset_preview";
                return;
            }
            reason = "Unity AssetPreviewでサムネイルを生成できませんでした（非対応シェーダまたは空メッシュ）";
        }

        public static void InspectPrefabs() {
            var data = Path.Combine(Directory.GetParent(Application.dataPath).FullName, "Library/KaihenFactory");
            var reqPath = Path.Combine(data, "inspect-request.json");
            var req = JsonUtility.FromJson<InspectRequest>(File.ReadAllText(reqPath));
            var targets = req?.targets ?? Array.Empty<InspectTarget>();
            if (targets.Any(t => AssetDatabase.LoadAssetAtPath<GameObject>(t.asset_path) == null)) {
                AssetDatabase.Refresh(ImportAssetOptions.ForceSynchronousImport);
            }
            var results = new List<InspectItemResult>(targets.Length);
            foreach (var t in targets) {
                var item = new InspectItemResult {
                    cache_key = t.cache_key,
                    source_kind = t.source_kind,
                    package_sha256 = t.package_sha256,
                    prefab_guid = t.prefab_guid,
                    prefab_path = t.prefab_path ?? t.asset_path,
                    preview_source = "none",
                    preview_reason = "",
                    error = "",
                    source_prefab_chain = Array.Empty<string>(),
                    nested_prefabs = Array.Empty<string>(),
                    blendshapes = Array.Empty<string>(),
                    materials = Array.Empty<string>(),
                    attachable_paths = Array.Empty<string>(),
                };
                try {
                    var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(t.asset_path);
                    if (prefab == null) {
                        item.error = "Prefab not found at " + t.asset_path;
                        item.preview_reason = "Prefabを読み込めません";
                        results.Add(item);
                        continue;
                    }
                    item.prefab_asset_type = PrefabUtility.GetPrefabAssetType(prefab).ToString();
                    item.has_avatar_descriptor = Components(prefab, DescriptorType).Length > 0;
                    item.has_pipeline_manager = Components(prefab, PipelineType).Length > 0;
                    var anim = prefab.GetComponent<Animator>();
                    item.has_animator = anim != null;
                    item.is_humanoid = anim != null && anim.isHuman;
                    var smrs = prefab.GetComponentsInChildren<SkinnedMeshRenderer>(true);
                    var mrs = prefab.GetComponentsInChildren<MeshRenderer>(true);
                    item.has_skinned_mesh = smrs.Length > 0;
                    item.has_mesh_renderer = mrs.Length > 0;
                    var allComponents = prefab.GetComponentsInChildren<Component>(true);
                    item.has_modular_avatar = allComponents.Any(c => c != null &&
                        c.GetType().Namespace?.StartsWith("nadena.dev.modular_avatar", StringComparison.Ordinal) == true);
                    item.has_vrcfury = allComponents.Any(c => c != null &&
                        (c.GetType().Namespace?.StartsWith("VF.", StringComparison.Ordinal) == true ||
                         c.GetType().FullName == "VRCFury"));
                    item.missing_scripts = prefab.GetComponentsInChildren<Transform>(true)
                        .Sum(tr => GameObjectUtility.GetMonoBehavioursWithMissingScriptCount(tr.gameObject));

                    var chain = new List<string>();
                    var seenChain = new HashSet<GameObject>();
                    var cur = PrefabUtility.GetCorrespondingObjectFromSource(prefab);
                    while (cur != null && seenChain.Add(cur) && chain.Count < 16) {
                        var sp = AssetDatabase.GetAssetPath(cur);
                        if (!string.IsNullOrEmpty(sp)) chain.Add(NormalizeInspectPath(sp, t.source_kind));
                        cur = PrefabUtility.GetCorrespondingObjectFromSource(cur);
                    }
                    item.source_prefab_chain = chain.ToArray();

                    var nested = new SortedSet<string>(StringComparer.Ordinal);
                    var attachables = new List<string>();
                    var seenAttach = new HashSet<string>(StringComparer.Ordinal);
                    foreach (var tr in prefab.GetComponentsInChildren<Transform>(true)) {
                        if (tr.gameObject != prefab) {
                            if (PrefabUtility.IsAnyPrefabInstanceRoot(tr.gameObject)) {
                                var src = PrefabUtility.GetCorrespondingObjectFromSource(tr.gameObject);
                                var sp = src != null ? AssetDatabase.GetAssetPath(src) : "";
                                if (!string.IsNullOrEmpty(sp)) nested.Add(NormalizeInspectPath(sp, t.source_kind));
                            }
                            if (seenAttach.Count < 120) {
                                var rel = AnimationUtility.CalculateTransformPath(tr, prefab.transform);
                                if (!string.IsNullOrEmpty(rel) && seenAttach.Add(rel)) attachables.Add(rel);
                            }
                        }
                    }
                    item.nested_prefabs = nested.ToArray();
                    item.attachable_paths = attachables.ToArray();

                    var bshapes = new List<string>();
                    var seenShapes = new HashSet<string>(StringComparer.Ordinal);
                    foreach (var smr in smrs) {
                        if (smr == null || smr.sharedMesh == null) continue;
                        var cnt = smr.sharedMesh.blendShapeCount;
                        for (var i = 0; i < cnt && bshapes.Count < 200; i++) {
                            var nm = smr.sharedMesh.GetBlendShapeName(i);
                            if (!string.IsNullOrEmpty(nm) && seenShapes.Add(nm)) bshapes.Add(nm);
                        }
                    }
                    item.blendshapes = bshapes.ToArray();

                    var mats = new List<string>();
                    var seenMats = new HashSet<string>(StringComparer.Ordinal);
                    foreach (var r in prefab.GetComponentsInChildren<Renderer>(true)) {
                        if (r == null || r.sharedMaterials == null) continue;
                        foreach (var m in r.sharedMaterials) {
                            if (m != null && !string.IsNullOrEmpty(m.name) && seenMats.Add(m.name) && mats.Count < 100)
                                mats.Add(m.name);
                        }
                    }
                    item.materials = mats.ToArray();

                    if (t.need_preview && !string.IsNullOrEmpty(t.preview_output_path)) {
                        RenderPrefabPreview(prefab, t.asset_path, t.preview_output_path, out var ok, out var src, out var reason);
                        item.preview_png = ok;
                        item.preview_source = src;
                        item.preview_reason = reason;
                    }
                } catch (Exception ex) {
                    item.error = ex.GetType().Name + ": " + ex.Message;
                    if (string.IsNullOrEmpty(item.preview_reason))
                        item.preview_reason = "検査エラー: " + ex.Message;
                }
                results.Add(item);
            }
            WriteReceipt(Path.Combine(data, "inspect-result.json"), new InspectResult { items = results.ToArray() });
        }

        static object ReflectedValue(object obj, string name) {
            var t = obj.GetType();
            const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static;
            var f = t.GetField(name, flags);
            if (f != null) return f.GetValue(obj);
            var p = t.GetProperty(name, flags);
            if (p != null) return p.GetValue(obj);
            throw new MissingMemberException(t.FullName, name);
        }

        static void SetReflectedValue(object obj, string name, object value) {
            var t = obj.GetType();
            const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static;
            var f = t.GetField(name, flags);
            if (f != null) { f.SetValue(obj, value); return; }
            var p = t.GetProperty(name, flags);
            if (p != null) { p.SetValue(obj, value); return; }
            throw new MissingMemberException(t.FullName, name);
        }

        static object InvokeReflected(object obj, string name, params object[] args) {
            var t = obj.GetType();
            const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static;
            var m = t.GetMethods(flags).FirstOrDefault(cand => cand.Name == name && cand.GetParameters().Length == args.Length)
                ?? throw new MissingMethodException(t.FullName, name);
            return m.Invoke(obj, args);
        }

        static string NormalizeCharKey(string s) =>
            new string((s ?? "").Where(char.IsLetterOrDigit).ToArray()).ToLowerInvariant();

        static UnityEngine.Object ResolveAvatarBaseFbx(GameObject avatar) {
            var anim = avatar.GetComponent<Animator>();
            if (anim != null && anim.avatar != null) {
                var p = AssetDatabase.GetAssetPath(anim.avatar);
                if (!string.IsNullOrEmpty(p) && p.EndsWith(".fbx", StringComparison.OrdinalIgnoreCase))
                    return AssetDatabase.LoadAssetAtPath<UnityEngine.Object>(p);
            }
            foreach (var smr in avatar.GetComponentsInChildren<SkinnedMeshRenderer>(true)) {
                if (smr != null && smr.sharedMesh != null) {
                    var p = AssetDatabase.GetAssetPath(smr.sharedMesh);
                    if (!string.IsNullOrEmpty(p) && p.EndsWith(".fbx", StringComparison.OrdinalIgnoreCase))
                        return AssetDatabase.LoadAssetAtPath<UnityEngine.Object>(p);
                }
            }
            return null;
        }

        static void FinalizeAvatarVariant(
            Job job, string data, GameObject avatar, GameObject[] items, List<string> createdAssets,
            string stage1Config, string stage2Config, string[] convertedPaths, string[] convertedGuids) {
            var projectRoot = Directory.GetParent(Application.dataPath).FullName;
            var output = PrefabDirectory + "/" + job.selection_id + ".prefab";
            var cau = SettingDirectory + "/" + job.selection_id + ".asset";
            EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
            var instance = (GameObject)PrefabUtility.InstantiatePrefab(avatar);
            var savedOk = false;
            var warnings = new List<string>();
            var validationErrors = new List<string>();
            var cowMaterials = new Dictionary<Material, Material>();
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
                var attachedOutfits = new List<GameObject>(items.Length);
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
                    attachedOutfits.Add(outfit);
                }
                var scaleSummary = ApplyScaleCompensation(instance, attachedOutfits, warnings);
                for (var i = 0; i < attachedOutfits.Count; i++) {
                    var spec = FitSpecForItem(job, i);
                    if (!string.Equals(spec.fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase)) {
                        SyncCompatibleNativeBodyBlendshapes(instance, attachedOutfits[i], job.overrides, warnings);
                    }
                }
                ApplyOverrides(instance, job, cowMaterials, createdAssets);
                RepairMaterialsOnInstance(instance, job, cowMaterials, createdAssets, warnings);
                ApplyStandardAdjustments(instance, job);
                PrepareQuestAndIosSettings(instance, job, warnings);
                ValidateRigAndGimmicks(instance, job, attachedOutfits.ToArray(), warnings, validationErrors,
                    out var maxPosDelta, out var maxRotDelta);
                var sdkAutofix = TryRunSdkValidationAndAutoFix(instance, warnings, validationErrors);
                if (validationErrors.Count > 0) {
                    throw new InvalidOperationException("Avatar validation failed: " + string.Join("; ", validationErrors));
                }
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
                EditorUtility.SetDirty(setting);
                AssetDatabase.SaveAssets();
                AssetDatabase.SaveAssetIfDirty(saved);
                AssetDatabase.SaveAssetIfDirty(setting);
                savedOk = true;

                DependencyFile[] depSnapshot = Array.Empty<DependencyFile>();
                try {
                    depSnapshot = Dependencies(projectRoot, output, cau);
                } catch (Exception depEx) {
                    warnings.Add("Build dependency snapshot skipped: " + depEx.GetType().Name + ": " + depEx.Message);
                }

                RenderMultiAnglePreviews(
                    saved, job.selection_id, projectRoot,
                    out var previewPaths, out var previewStatus, out var previewReason);

                var requestedVis = string.IsNullOrWhiteSpace(job.visibility)
                    ? (string.IsNullOrEmpty(job.blueprint_id) ? "private" : "preserve")
                    : job.visibility.Trim().ToLowerInvariant();
                var visNote = requestedVis == "public"
                    ? "Public upload requested (CAU 0.3.12 defaults new uploads to Private; confirm visibility in VRCSDK Control Panel/VRChat after upload)."
                    : (requestedVis == "preserve"
                        ? "Preserve existing avatar visibility on VRChat during update."
                        : "Private upload setting requested.");

                var result = new Result {
                    selection_id = job.selection_id, request_hash = job.request_hash,
                    attempt_id = job.attempt_id,
                    output_prefab_guid = AssetDatabase.AssetPathToGUID(output), output_prefab_path = output,
                    requested_blueprint_id = job.blueprint_id, platforms = job.platforms,
                    requested_visibility = requestedVis, visibility_note = visNote,
                    upload_setting_id = cau, state = "cau_registered",
                    fit_mode = string.IsNullOrWhiteSpace(job.fit_mode) ? "native" : job.fit_mode,
                    source_character = job.source_character, target_character = job.target_character,
                    profile_id = job.profile_id,
                    mochifitter_stage1_config = stage1Config, mochifitter_stage2_config = stage2Config,
                    converted_outfit_prefab_paths = convertedPaths.Where(s => !string.IsNullOrEmpty(s)).ToArray(),
                    converted_outfit_prefab_guids = convertedGuids.Where(s => !string.IsNullOrEmpty(s)).ToArray(),
                    scale_compensation = scaleSummary,
                    retarget_max_pos_delta = maxPosDelta,
                    retarget_max_rot_delta = maxRotDelta,
                    sdk_autofix_applied = sdkAutofix,
                    preview_status = previewStatus,
                    preview_reason = previewReason,
                    preview_paths = previewPaths,
                    validation_warnings = warnings.ToArray(),
                    validation_errors = validationErrors.ToArray(),
                    dependencies = depSnapshot,
                    output_sha256 = FileSha256(output), output_meta_sha256 = FileSha256(output + ".meta"),
                    setting_sha256 = FileSha256(cau), setting_meta_sha256 = FileSha256(cau + ".meta")
                };
                WriteReceipt(Path.Combine(data, "batch-result.json"), result);
            } finally {
                if (!savedOk) {
                    foreach (var assetPath in createdAssets) AssetDatabase.DeleteAsset(assetPath);
                    if (createdAssets.Count > 0) AssetDatabase.SaveAssets();
                }
                UnityEngine.Object.DestroyImmediate(instance);
            }
        }

        static ItemFitSpec FitSpecForItem(Job job, int idx) {
            if (job.item_fits != null) {
                var explicitSpec = job.item_fits.FirstOrDefault(f => f != null && f.item_index == idx);
                if (explicitSpec != null) {
                    return new ItemFitSpec {
                        item_index = idx,
                        fit_mode = string.IsNullOrWhiteSpace(explicitSpec.fit_mode) ? "native" : explicitSpec.fit_mode.Trim().ToLowerInvariant(),
                        source_character = string.IsNullOrWhiteSpace(explicitSpec.source_character) ? (job.source_character ?? "") : explicitSpec.source_character.Trim(),
                        target_character = string.IsNullOrWhiteSpace(explicitSpec.target_character) ? (job.target_character ?? "") : explicitSpec.target_character.Trim(),
                        profile_id = string.IsNullOrWhiteSpace(explicitSpec.profile_id) ? (job.profile_id ?? "") : explicitSpec.profile_id.Trim(),
                    };
                }
            }
            return new ItemFitSpec {
                item_index = idx,
                fit_mode = string.IsNullOrWhiteSpace(job.fit_mode) ? "native" : job.fit_mode.Trim().ToLowerInvariant(),
                source_character = job.source_character ?? "",
                target_character = job.target_character ?? "",
                profile_id = job.profile_id ?? "",
            };
        }

        static void RunMochiFitterSequence(
            Job job, string data, GameObject avatar, GameObject[] sourceItems, int idx,
            GameObject[] convertedItems, string[] convertedPaths, string[] convertedGuids,
            List<string> createdAssets, string stage1Cfg, string stage2Cfg) {
            if (idx >= sourceItems.Length) {
                FinalizeAvatarVariant(job, data, avatar, convertedItems, createdAssets,
                    stage1Cfg, stage2Cfg, convertedPaths, convertedGuids);
                if (Application.isBatchMode) EditorApplication.Exit(0);
                return;
            }
            var itemFit = FitSpecForItem(job, idx);
            if (!string.Equals(itemFit.fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase)) {
                convertedItems[idx] = sourceItems[idx];
                convertedPaths[idx] = "";
                convertedGuids[idx] = "";
                RunMochiFitterSequence(job, data, avatar, sourceItems, idx + 1,
                    convertedItems, convertedPaths, convertedGuids, createdAssets, stage1Cfg, stage2Cfg);
                return;
            }
            if (string.IsNullOrWhiteSpace(itemFit.source_character) || string.IsNullOrWhiteSpace(itemFit.target_character))
                throw new InvalidOperationException($"Item #{idx + 1} with fit_mode='mochifitter' requires source_character and target_character");
            var orsType = AppDomain.CurrentDomain.GetAssemblies()
                .Select(a => a.GetType("OutfitRetargetingSystem", false))
                .FirstOrDefault(t => t != null)
                ?? throw new InvalidOperationException("MochiFitter (OutfitRetargetingSystem) is not installed");
            var targetFbx = ResolveAvatarBaseFbx(avatar)
                ?? throw new InvalidOperationException("Cannot locate base avatar FBX for MochiFitter conversion");
            var window = ScriptableObject.CreateInstance(orsType);
            try {
                SetReflectedValue(window, "suppressResultDialogs", true);
                InvokeReflected(window, "SetLegacyBlenderModes", false);
                var shortId = job.selection_id.Substring(0, 8);
                var folderName = sourceItems.Length == 1 ? $"Kaihen_{shortId}" : $"Kaihen_{shortId}_{idx}";
                SetReflectedValue(window, "outputFolderName", folderName);
                SetReflectedValue(window, "targetPrefab", sourceItems[idx]);
                SetReflectedValue(window, "baseFbxAsset", targetFbx);
                InvokeReflected(window, "ScanConversionOptions");

                var conversions = (IList)ReflectedValue(window, "availableConversions");
                var wantSrc = NormalizeCharKey(itemFit.source_character);
                var wantDst = NormalizeCharKey(itemFit.target_character);
                var wantFc = wantSrc.Contains("fc", StringComparison.Ordinal) ||
                             wantDst.Contains("fc", StringComparison.Ordinal) ||
                             (itemFit.profile_id ?? "").ToLowerInvariant().Contains("fc");
                var profTokens = Regex.Split((itemFit.profile_id ?? "").ToLowerInvariant(), @"[^a-z0-9]+")
                    .Where(t => t.Length >= 3 && t != "http" && t != "https").ToArray();
                object matchedConv = null;
                var bestScore = -1;
                foreach (var conv in conversions) {
                    var cSrcRaw = ReflectedValue(conv, "sourceAvatarName") as string ?? "";
                    var cDstRaw = ReflectedValue(conv, "targetAvatarName") as string ?? "";
                    var cSrc = NormalizeCharKey(cSrcRaw);
                    var cDst = NormalizeCharKey(cDstRaw);
                    var srcExact = cSrc == wantSrc;
                    var dstExact = cDst == wantDst;
                    var srcPrefix = srcExact || cSrc.StartsWith(wantSrc, StringComparison.Ordinal);
                    var dstPrefix = dstExact || cDst.StartsWith(wantDst, StringComparison.Ordinal);
                    if (!srcPrefix || !dstPrefix) continue;
                    var disp = (ReflectedValue(conv, "displayName") as string ?? "").ToLowerInvariant();
                    var cfg = ((ReflectedValue(conv, "templateStage2Config") as string) ??
                               (ReflectedValue(conv, "configFilePath") as string) ?? "").ToLowerInvariant();
                    var isFc = cSrcRaw.ToLowerInvariant().Contains("_fc") || cDstRaw.ToLowerInvariant().Contains("_fc") ||
                               disp.Contains("_fc") || cfg.Contains("_fc");
                    if (!wantFc && isFc && !(srcExact && dstExact)) continue;
                    var score = (srcExact ? 100 : 10) + (dstExact ? 100 : 10) + (wantFc == isFc ? 20 : 0);
                    foreach (var tok in profTokens) {
                        if (disp.Contains(tok) || cfg.Contains(tok)) score += 40;
                    }
                    if (score > bestScore) {
                        bestScore = score;
                        matchedConv = conv;
                    }
                }
                if (matchedConv == null)
                    throw new InvalidOperationException(
                        $"MochiFitter conversion pair not found: {itemFit.source_character} -> {itemFit.target_character}");

                var tgtName = (string)ReflectedValue(matchedConv, "targetAvatarName");
                var srcName = (string)ReflectedValue(matchedConv, "sourceAvatarName");
                var srcDisplay = ReflectedValue(matchedConv, "displayName") as string ?? srcName;
                var convStage1 = ReflectedValue(matchedConv, "templateStage1Config") as string ?? "";
                var convStage2 = ReflectedValue(matchedConv, "templateStage2Config") as string ?? ReflectedValue(matchedConv, "configFilePath") as string ?? "";
                if (string.IsNullOrEmpty(stage1Cfg)) stage1Cfg = convStage1;
                if (string.IsNullOrEmpty(stage2Cfg)) stage2Cfg = convStage2;

                var tgtList = (IList)ReflectedValue(window, "targetAvatarNames");
                var tgtIdx = -1;
                for (var j = 0; j < tgtList.Count; j++) {
                    if (string.Equals(tgtList[j] as string, tgtName, StringComparison.Ordinal)) { tgtIdx = j; break; }
                }
                if (tgtIdx < 0) throw new InvalidOperationException("Target character index missing: " + tgtName);
                SetReflectedValue(window, "selectedTargetAvatarIndex", tgtIdx);
                SetReflectedValue(window, "selectedTargetAvatarName", tgtName);
                InvokeReflected(window, "UpdateSourceAvatarNames");

                var srcList = (IList)ReflectedValue(window, "sourceAvatarNamesForTarget");
                var srcIdx = -1;
                var wantSrcNorm = NormalizeCharKey(srcName);
                for (var j = 0; j < srcList.Count; j++) {
                    var cand = srcList[j] as string;
                    if (string.Equals(cand, srcDisplay, StringComparison.Ordinal) ||
                        string.Equals(cand, srcName, StringComparison.Ordinal) ||
                        NormalizeCharKey(cand).StartsWith(wantSrcNorm, StringComparison.Ordinal)) {
                        srcIdx = j;
                        break;
                    }
                }
                if (srcIdx < 0) {
                    var availSrc = string.Join(", ", srcList.Cast<object>().Select(x => x?.ToString() ?? ""));
                    throw new InvalidOperationException($"Source character index missing: {srcDisplay} / {srcName} (available: {availSrc})");
                }
                SetReflectedValue(window, "selectedSourceAvatarIndex", srcIdx);
                SetReflectedValue(window, "selectedSourceAvatarName", srcName);
                InvokeReflected(window, "UpdateConfigFromSelection");
                SetReflectedValue(window, "baseFbxAsset", targetFbx);
                InvokeReflected(window, "SyncBaseFbxPath");

                var preflight = (IList)InvokeReflected(window, "ComputeRetargetPreflight");
                if (preflight != null) {
                    var errors = new List<string>();
                    foreach (var finding in preflight) {
                        var sev = ReflectedValue(finding, "Severity")?.ToString();
                        if (sev == "Error") {
                            var id = ReflectedValue(finding, "Id") as string;
                            var titleObj = ReflectedValue(finding, "Title");
                            var detailObj = ReflectedValue(finding, "Detail");
                            var title = titleObj != null ? InvokeReflected(titleObj, "Get", true) as string : "";
                            var detail = detailObj != null ? InvokeReflected(detailObj, "Get", true) as string : "";
                            errors.Add($"[{id}] {title}: {detail}");
                        }
                    }
                    if (errors.Count > 0)
                        throw new InvalidOperationException("MochiFitter preflight failed: " + string.Join(" | ", errors));
                }

                SetReflectedValue(window, "lastRetargetFailureText", "");
                SetReflectedValue(window, "lastRetargetResultPrefabPath", "");
                InvokeReflected(window, "ExecuteBlenderScript");
            } catch {
                UnityEngine.Object.DestroyImmediate(window);
                throw;
            }

            var deadline = DateTime.UtcNow.AddSeconds(300);
            EditorApplication.CallbackFunction poller = null;
            poller = () => {
                try {
                    var active = (bool)ReflectedValue(window, "isProcessing");
                    if (active && DateTime.UtcNow < deadline) return;
                    EditorApplication.update -= poller;
                    if (active) {
                        try { InvokeReflected(window, "CancelProcessing"); } catch { }
                        UnityEngine.Object.DestroyImmediate(window);
                        throw new TimeoutException("MochiFitter conversion timed out after 300s");
                    }
                    var failText = ReflectedValue(window, "lastRetargetFailureText") as string;
                    var outPath = ReflectedValue(window, "lastRetargetResultPrefabPath") as string;
                    UnityEngine.Object.DestroyImmediate(window);
                    if (!string.IsNullOrEmpty(failText))
                        throw new InvalidOperationException("MochiFitter failed: " + failText);
                    if (string.IsNullOrEmpty(outPath))
                        throw new InvalidOperationException("MochiFitter finished without generating an output prefab");
                    AssetDatabase.Refresh(ImportAssetOptions.ForceSynchronousImport);
                    var normalizedOutPath = outPath.Replace('\\', '/');
                    var outGuid = AssetDatabase.AssetPathToGUID(normalizedOutPath);
                    if (string.IsNullOrEmpty(outGuid))
                        throw new InvalidOperationException("MochiFitter output GUID not found at: " + normalizedOutPath);
                    var convPrefab = Prefab(outGuid);
                    if (Components(convPrefab, DescriptorType).Length != 0 || Components(convPrefab, PipelineType).Length != 0)
                        throw new InvalidOperationException("MochiFitter output unexpectedly contains an avatar descriptor");
                    convertedItems[idx] = convPrefab;
                    convertedPaths[idx] = normalizedOutPath;
                    convertedGuids[idx] = outGuid;
                    createdAssets.Add(normalizedOutPath);
                    RunMochiFitterSequence(job, data, avatar, sourceItems, idx + 1,
                        convertedItems, convertedPaths, convertedGuids, createdAssets, stage1Cfg, stage2Cfg);
                } catch (Exception ex) {
                    EditorApplication.update -= poller;
                    Debug.LogException(ex);
                    foreach (var assetPath in createdAssets) AssetDatabase.DeleteAsset(assetPath);
                    if (createdAssets.Count > 0) AssetDatabase.SaveAssets();
                    if (Application.isBatchMode) EditorApplication.Exit(1);
                }
            };
            EditorApplication.update += poller;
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
            var createdAssets = new List<string>();
            var anyMochi = items.Length > 0 && (
                Enumerable.Range(0, items.Length).Any(i =>
                    string.Equals(FitSpecForItem(job, i).fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase)) ||
                string.Equals(job.fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase));
            if (anyMochi) {
                try {
                    if (items.Length == 0)
                        throw new InvalidOperationException("MochiFitter request requires outfit items");
                    RunMochiFitterSequence(
                        job, data, avatar, items, 0,
                        new GameObject[items.Length], new string[items.Length], new string[items.Length],
                        createdAssets, "", "");
                    return;
                } catch (Exception ex) {
                    Debug.LogException(ex);
                    if (Application.isBatchMode) EditorApplication.Exit(1);
                    throw;
                }
            }
            FinalizeAvatarVariant(job, data, avatar, items, createdAssets, "", "", Array.Empty<string>(), Array.Empty<string>());
        }
    }
}
