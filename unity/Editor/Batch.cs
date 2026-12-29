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
using UnityEngine.SceneManagement;
using Anatawa12.ContinuousAvatarUploader.Editor;
using Suzuryg.FaceEmo.AppMain;
using Suzuryg.FaceEmo.Components;
using Suzuryg.FaceEmo.Components.Data;
using Suzuryg.FaceEmo.Components.Settings;
using Suzuryg.FaceEmo.Domain;
using Suzuryg.FaceEmo.UseCase;
using Zenject;

namespace KaihenFactory {
    internal sealed class KaihenInspectModelPostprocessor : AssetPostprocessor {
        void OnPreprocessModel() {
            if (Batch.IsRunningBatchInspect && Application.isBatchMode &&
                assetPath != null && assetPath.StartsWith("Assets/__KaihenInspect__/", StringComparison.Ordinal) &&
                assetImporter is ModelImporter mi) {
                mi.materialLocation = ModelImporterMaterialLocation.InPrefab;
                mi.materialImportMode = ModelImporterMaterialImportMode.None;
            }
        }
    }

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
            public string expected_stage1_config, expected_stage2_config;
        }
        [Serializable] public class ItemFitResult {
            public int item_index;
            public string fit_mode, source_character, target_character, profile_id;
            public string stage1_config, stage2_config;
            public string converted_prefab_path, converted_prefab_guid;
        }
        [Serializable] public class RendererNode {
            public string path, name, renderer_type;
            public bool active;
            public string[] material_names, shader_names;
            public int vertex_count, bone_count, null_bone_count, missing_material_slots;
            public float[] bounds_center, bounds_size;
        }
        [Serializable] public class VisualQaCheck {
            public string code, severity, summary, metric;
        }
        [Serializable] public class FaceEmoPrecheckCheck {
            public string code, severity, summary, path, field;
        }
        // Item 212: Face Emo expression preset captured from the temporary
        // in-memory preview clone. Overrides use the same BlendShape/Toggle
        // format as request overrides so choosing a default expression persists
        // and restores through the existing override pipeline.
        [Serializable] public class ExpressionOverrideResult {
            public string kind, target_path, name;
            public float value;
            public bool enabled;
        }
        [Serializable] public class ExpressionPresetResult {
            public string id, display_name, preview_path;
            public ExpressionOverrideResult[] overrides;
        }
        [Serializable] public class Job {
            public string selection_id, request_hash, avatar_name, avatar_display_name, output_name, display_name, avatar_prefab_guid, attempt_id, blueprint_id;
            public int display_name_schema;
            public string[] item_display_names;
            public string fit_mode, source_character, target_character, profile_id;
            public string visibility;
            public bool public_confirmed;
            public bool strip_base_clothing;
            public string[] item_guids, platforms, remove_objects, mod_base_remove_objects, mod_base_keep_objects, item_attach_targets;
            public ItemRemoval[] item_removals;
            public ItemFitSpec[] item_fits;
            public OverrideSpec[] overrides;
            public bool has_floor_adjust_offset;
            public float floor_adjust_offset;
            public string[] combination_rule_hits, auto_combination_adjustments;
        }
        [Serializable] public class Result {
            public string selection_id, request_hash, output_name, output_prefab_guid, output_prefab_path, upload_setting_id, state, attempt_id;
            public string output_sha256, output_meta_sha256, setting_sha256, setting_meta_sha256;
            public string requested_blueprint_id, requested_visibility, visibility_note;
            public string fit_mode, source_character, target_character, profile_id;
            public string mochifitter_stage1_config, mochifitter_stage2_config;
            public string[] converted_outfit_prefab_paths, converted_outfit_prefab_guids;
            public ItemFitResult[] item_fit_results;
            public string[] platforms;
            public string scale_compensation;
            public float retarget_max_pos_delta, retarget_max_rot_delta;
            public bool sdk_autofix_applied;
            public string preview_status, preview_reason;
            public string[] preview_paths;
            public string face_preview_path, expression_status, expression_reason;
            public string[] expression_skipped_reasons;
            public ExpressionPresetResult[] expression_presets;
            public string visual_qa_status, visual_qa_summary;
            public VisualQaCheck[] visual_qa_checks;
            public string[] mod_base_applied_removals, mod_base_remaining_active;
            public string[] combination_rule_hits, auto_combination_adjustments;
            public string[] validation_warnings, validation_errors;
            public DependencyFile[] dependencies;
            public string faceemo_precheck_status, faceemo_precheck_summary;
            public FaceEmoPrecheckCheck[] faceemo_precheck_checks;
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
            public RendererNode[] renderer_nodes;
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
        static void RollbackCreatedAssets(List<string> createdAssets) {
            if (createdAssets == null || createdAssets.Count == 0) return;
            // Item 236: delete dependents before the assets they reference. The
            // saved Variant references the generated Face Emo prefab/project
            // assets, and createdAssets tracks those dependencies first. Removing
            // the Variant first prevents Unity from reimporting it against a
            // deleted nested prefab and logging a spurious
            // "Missing Nested Prefab Asset: FaceEmoPrefab" warning on rollback.
            foreach (var assetPath in KaihenAssetRollback.DeletionOrder(createdAssets))
                AssetDatabase.DeleteAsset(assetPath);
            AssetDatabase.SaveAssets();
        }
        [Serializable] sealed class UploadEvent {
            public DependencyFile[] dependencies;
            public int schema_version = 1;
            public string event_id, event_type = "upload", selection_id, request_hash,
                attempt_id, output_prefab_guid, prefab_sha256, upload_setting_id, platform = "windows",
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

        // Item 203: resolve the deterministic user-facing output name from the job.
        // Python validates collisions before launching Unity; here we re-validate
        // the base/collision shape. Legacy jobs (schema 0/1) keep the older
        // fallback for already-saved requests; schema >= 2 fails closed instead
        // of substituting Avatar/Outfit or an empty output name.
        static string OutputName(Job job) {
            if (job == null) throw new InvalidOperationException("Incomplete request");
            if (job.display_name_schema < 0 || job.display_name_schema > 2)
                throw new InvalidOperationException("表示名スキーマが未対応です。再同期して保存し直してください。");
            var strict = job.display_name_schema >= 2;
            if (strict) {
                if (!KaihenNaming.IsValidDisplaySegment(job.avatar_display_name))
                    throw new InvalidOperationException("新方式の予約にはアバターの表示名が必要です。再同期して選び直してください。");
                var strictItems = job.item_display_names ?? Array.Empty<string>();
                if (job.item_guids == null || strictItems.Length != job.item_guids.Length)
                    throw new InvalidOperationException("新方式の予約には衣装の表示名が必要です。再同期して選び直してください。");
                foreach (var itemName in strictItems)
                    if (!KaihenNaming.IsValidDisplaySegment(itemName))
                        throw new InvalidOperationException("新方式の予約には衣装の表示名が必要です。再同期して選び直してください。");
            }
            var avatar = !string.IsNullOrWhiteSpace(job.avatar_display_name)
                ? job.avatar_display_name
                : (strict ? "" : (job.avatar_name ?? ""));
            var itemNames = job.item_display_names ?? Array.Empty<string>();
            var baseName = KaihenNaming.SystematicName(avatar, itemNames);
            if (string.IsNullOrWhiteSpace(job.output_name)) {
                if (strict) throw new InvalidOperationException("新方式の予約には出力名が必要です。再同期して選び直してください。");
                return baseName;
            }
            var candidate = job.output_name.Trim();
            if (!KaihenNaming.IsValidResolvedName(candidate, baseName))
                throw new InvalidOperationException("Invalid output name");
            return candidate;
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
            var legacyPath = PrefabDirectory + "/" + id + ".prefab";
            foreach (var f in new[] { resultPath, Path.Combine(root, legacyPath), Path.Combine(root, settingPath), dir }) {
                for (var part = f; part != root; part = Path.GetDirectoryName(part)) {
                    if (string.IsNullOrEmpty(part)) throw new InvalidOperationException("Path outside project");
                    if ((File.Exists(part) || Directory.Exists(part)) &&
                        (File.GetAttributes(part) & FileAttributes.ReparsePoint) != 0)
                        throw new InvalidOperationException("Link in upload or history path");
                }
            }
            var result = JsonUtility.FromJson<Result>(File.ReadAllText(resultPath));
            var path = result != null && KaihenNaming.IsValidPrefabPath(result.output_prefab_path)
                ? result.output_prefab_path
                : legacyPath;
            for (var part = Path.Combine(root, path); part != root; part = Path.GetDirectoryName(part)) {
                if (string.IsNullOrEmpty(part)) throw new InvalidOperationException("Path outside project");
                if ((File.Exists(part) || Directory.Exists(part)) &&
                    (File.GetAttributes(part) & FileAttributes.ReparsePoint) != 0)
                    throw new InvalidOperationException("Link in upload or history path");
            }
            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(path);
            if (result == null || prefab == null || result.selection_id != id || result.state != "cau_registered" ||
                !KaihenNaming.IsValidPrefabPath(result.output_prefab_path) ||
                string.Equals(result.visual_qa_status, "failed", StringComparison.Ordinal) ||
                string.Equals(result.faceemo_precheck_status, "failed", StringComparison.Ordinal) ||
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
        [Serializable] sealed class UploadCatalog {
            public int schema_version;
            public ReviewCatalogRow[] uploads;
        }
        [Serializable] sealed class HistoryRef {
            public string selection_id, supersedes_selection_id, event_type, decision;
        }
        const string SceneInspectPrefix = "[KaihenFactory Inspect] ";

        static bool EnsureControlPanelOpen() {
            try {
                var panelType = FindTypeInLoadedAssemblies("VRCSdkControlPanel");
                if (panelType == null) return false;
                var panelWindow = panelType.GetField("window", BindingFlags.Public | BindingFlags.Static)?.GetValue(null) as UnityEngine.Object;
                if (panelWindow != null) return true;
                return EditorApplication.ExecuteMenuItem("VRChat SDK/Show Control Panel");
            } catch (Exception ex) {
                Debug.LogWarning("KaihenFactory: could not open VRChat SDK Control Panel automatically: " + ex.GetType().Name);
                return false;
            }
        }

        static bool IsCauUploadInProgress() {
            try {
                var orchestrator = typeof(AvatarUploadSetting).Assembly.GetType(
                    "Anatawa12.ContinuousAvatarUploader.Editor.UploadOrchestrator", false);
                var method = orchestrator?.GetMethod("IsUploadInProgress", BindingFlags.Static | BindingFlags.Public);
                return method != null && (bool)method.Invoke(null, null);
            } catch {
                return false;
            }
        }

        static bool PopulateCauWindow(AvatarUploadSetting[] settings) {
            var cauWindow = ContinuousAvatarUploader.OpenWindow();
            if (cauWindow == null) return false;
            if (IsCauUploadInProgress()) {
                Debug.LogWarning("KaihenFactory: CAU upload is already in progress; focused Continuous Avatar Uploader without modifying its list.");
                cauWindow.Focus();
                return false;
            }
            var so = new SerializedObject(cauWindow);
            so.Update();
            var prop = so.FindProperty("settingsOrGroups");
            if (prop != null && prop.isArray) {
                prop.ClearArray();
                prop.arraySize = settings.Length;
                for (var i = 0; i < settings.Length; i++) {
                    prop.GetArrayElementAtIndex(i).objectReferenceValue = settings[i];
                }
                prop.isExpanded = true;
                so.ApplyModifiedPropertiesWithoutUndo();
            }
            EditorUtility.SetDirty(cauWindow);
            cauWindow.Repaint();
            cauWindow.Focus();
            return true;
        }

        static List<string> FindActiveSceneAvatarNames(GameObject excludeRoot = null) {
            var names = new List<string>();
            for (var i = 0; i < SceneManager.sceneCount; i++) {
                var scene = SceneManager.GetSceneAt(i);
                if (!scene.IsValid() || !scene.isLoaded) continue;
                foreach (var rootGo in scene.GetRootGameObjects()) {
                    if (rootGo == null || rootGo == excludeRoot) continue;
                    foreach (var comp in Components(rootGo, DescriptorType)) {
                        if (comp != null && comp.gameObject.activeInHierarchy) {
                            names.Add(comp.gameObject.name);
                        }
                    }
                }
            }
            return names;
        }

        static int ClearSceneInspectPreviews() {
            var removed = 0;
            for (var i = 0; i < SceneManager.sceneCount; i++) {
                var scene = SceneManager.GetSceneAt(i);
                if (!scene.IsValid() || !scene.isLoaded) continue;
                foreach (var rootGo in scene.GetRootGameObjects().ToArray()) {
                    if (rootGo != null && rootGo.name.StartsWith(SceneInspectPrefix, StringComparison.Ordinal)) {
                        UnityEngine.Object.DestroyImmediate(rootGo);
                        removed++;
                    }
                }
            }
            return removed;
        }

        static string ReviewSelectionManifestPath(string root) {
            var expected = Path.GetFullPath(Path.Combine(root, "Library/KaihenFactory/review-selection.json"));
            var args = Environment.GetCommandLineArgs();
            for (var i = 0; i < args.Length - 1; i++) {
                if (args[i] != "-kaihenReviewSelection") continue;
                var supplied = Path.GetFullPath(args[i + 1]);
                var comparison = Application.platform == RuntimePlatform.WindowsEditor
                    ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
                if (!string.Equals(supplied, expected, comparison))
                    throw new InvalidOperationException("送信対象の確認情報のパスが不正です。GUIから選び直してください。");
                return expected;
            }
            throw new InvalidOperationException("送信対象が選択されていません。GUIで送信するコーデを1件以上選んでから「Unity (CAU) を開く」を押してください。");
        }

        // Explicit launch from the selector, never an automatic upload or a startup hook.
        public static void OpenReview() {
            if (Application.isBatchMode) return;
            EditorApplication.delayCall += SelectPendingUploads;
        }

        // Item 390: Explicit opt-in auto-upload route (owner avatars/worlds only, default private).
        // Never runs automatically, never touches credentials/tokens/cookies, and stops fail-closed
        // when logged out, awaiting 2FA, mismatched owner, missing writer.lock, or FaceEmo leftovers.
        [MenuItem("Tools/KaihenFactory/Dry-run auto-upload selected")]
        public static void MenuDryRunAutoUploadSelected() {
            AutoUploadSelectedAsync(new AutoUploadOptions {
                opt_in = true,
                owner_confirm_token = KaihenAutoUploadGuard.RequiredConfirmToken,
                visibility = "private",
                allow_public_override = false,
                dry_run = true,
            });
        }

        [MenuItem("Tools/KaihenFactory/Auto-upload selected (private)")]
        public static void MenuAutoUploadSelectedPrivate() {
            var confirmed = EditorUtility.DisplayDialog(
                "KaihenFactory: 非公開アバター自動アップロード確認",
                "オーナー自身の private（非公開）アバター 1 件を VRChat SDK 経由でアップロードします。\n" +
                "VRChat SDK Control Panel で本人ログイン済みであることを確認してください。\n" +
                "public 公開は絶対に行いません。続行しますか？",
                "private でアップロード",
                "キャンセル");
            if (!confirmed) return;
            AutoUploadSelectedAsync(new AutoUploadOptions {
                opt_in = true,
                owner_confirm_token = KaihenAutoUploadGuard.RequiredConfirmToken,
                visibility = "private",
                allow_public_override = false,
                dry_run = false,
            });
        }

        public static void AutoUploadSelected() {
            if (!Application.isBatchMode) {
                EditorApplication.delayCall += () => AutoUploadSelectedAsync(null);
                return;
            }
            AutoUploadSelectedAsync(null);
        }

        static async void AutoUploadSelectedAsync(AutoUploadOptions optionOverrides) {
            string resultPath = null;
            var options = optionOverrides ?? new AutoUploadOptions { dry_run = true };
            string selectionId = "";
            string platform = "";
            string blueprintId = "";
            string outputSha256 = "";
            string enforcedVisibility = "";
            try {
                var args = Environment.GetCommandLineArgs();
                var manifestPath = GetArg(args, "-kaihenReviewSelection");
                resultPath = GetArg(args, "-kaihenAutoUploadResult");
                if (optionOverrides == null) {
                    var optIn = string.Equals(GetArg(args, "-kaihenAutoUploadOptIn"), "true", StringComparison.OrdinalIgnoreCase);
                    var confirmToken = GetArg(args, "-kaihenAutoUploadConfirm");
                    var visibility = GetArg(args, "-kaihenAutoUploadVisibility");
                    var allowPublicOverride = string.Equals(GetArg(args, "-kaihenAutoUploadAllowPublic"), "true", StringComparison.OrdinalIgnoreCase);
                    var dryRun = Array.IndexOf(args, "-kaihenAutoUploadDryRun") >= 0 ||
                                 string.Equals(GetArg(args, "-kaihenAutoUploadDryRun"), "true", StringComparison.OrdinalIgnoreCase);
                    options = new AutoUploadOptions {
                        opt_in = optIn,
                        owner_confirm_token = confirmToken,
                        visibility = visibility,
                        allow_public_override = allowPublicOverride,
                        dry_run = dryRun,
                    };
                }

                var root = Directory.GetParent(Application.dataPath).FullName;
                var lockPath = Path.Combine(root, "Library/KaihenFactory/writer.lock");
                var writerLockHeld = File.Exists(lockPath);
                var uploadInProgress = IsCauUploadInProgress();

                // Fast-fail opt-in and lock checks before loading assets.
                KaihenAutoUploadGuard.ValidateOptIn(options.opt_in, options.owner_confirm_token);
                KaihenAutoUploadGuard.ValidateLockAndIdle(writerLockHeld, uploadInProgress);

                if (string.IsNullOrEmpty(manifestPath) || !File.Exists(manifestPath))
                    throw new InvalidOperationException("送信対象が選択されていません。review-selection.json が見つかりません。");
                var catalogPath = Path.Combine(root, "Library/KaihenFactory/catalog.json");
                if (!File.Exists(catalogPath))
                    throw new InvalidOperationException("Refresh the KaihenFactory catalog first");
                var catalogBytes = File.ReadAllBytes(catalogPath);
                var catalogText = Encoding.UTF8.GetString(catalogBytes);
                if (catalogText.Length > 0 && catalogText[0] == '\uFEFF') catalogText = catalogText.Substring(1);
                var catalog = JsonUtility.FromJson<UploadCatalog>(catalogText);
                if (catalog == null || catalog.schema_version != 1 || catalog.uploads == null)
                    throw new InvalidOperationException("Refresh the KaihenFactory catalog first");
                var manifest = JsonUtility.FromJson<ReviewSelectionManifest>(File.ReadAllText(manifestPath));
                var selectedIds = KaihenReviewSelection.Validate(manifest, catalog.uploads, BytesSha256(catalogBytes));
                if (selectedIds.Count != 1)
                    throw new InvalidOperationException("Auto-upload currently accepts exactly 1 explicitly selected target.");

                selectionId = selectedIds[0];
                var row = catalog.uploads.First(r => r != null && r.selection_id == selectionId);
                platform = row.platform ?? "";
                var setting = AssetDatabase.LoadAssetAtPath<AvatarUploadSetting>(row.upload_setting_id);
                var input = ResolveUpload(setting);
                outputSha256 = input.result.output_sha256 ?? "";
                if (input.result.output_prefab_guid != row.output_prefab_guid)
                    throw new InvalidOperationException("Pending output changed; refresh the catalog");
                if (!string.IsNullOrEmpty(outputSha256) &&
                    FileSha256(Path.Combine(root, input.path)) != outputSha256)
                    throw new InvalidOperationException("Pending output changed; refresh the catalog");
                if (!string.IsNullOrEmpty(input.result.setting_sha256) &&
                    FileSha256(Path.Combine(root, row.upload_setting_id)) != input.result.setting_sha256)
                    throw new InvalidOperationException("Pending CAU setting changed; refresh the catalog");

                var prefabRoot = input.prefab as GameObject;
                if (prefabRoot == null)
                    throw new InvalidOperationException("Upload target prefab could not be loaded.");

                var faceEmoCount = CountFaceEmoEditorOnlyComponents(prefabRoot);
                var pipeline = prefabRoot.GetComponent<VRC.Core.PipelineManager>();
                blueprintId = pipeline != null ? (pipeline.blueprintId ?? "") : "";
                var isLoggedIn = VRC.Core.APIUser.IsLoggedIn;
                var currentUserId = isLoggedIn && VRC.Core.APIUser.CurrentUser != null
                    ? VRC.Core.APIUser.CurrentUser.id
                    : "";

                // Verify real owner from VRCApi when updating an existing blueprintId.
                // Never hardcode an empty author id for an existing avatar.
                string resolvedAuthorId = "";
                if (!string.IsNullOrEmpty(blueprintId)) {
                    if (!isLoggedIn || string.IsNullOrWhiteSpace(currentUserId))
                        throw new InvalidOperationException("VRChat SDK is not logged in (or waiting for 2FA). Cannot verify existing blueprint owner.");
                    var remoteAvatar = await VRC.SDKBase.Editor.Api.VRCApi.GetAvatar(blueprintId, forceRefresh: true);
                    if (string.IsNullOrWhiteSpace(remoteAvatar.AuthorId))
                        throw new InvalidOperationException("Could not verify owner for existing blueprint_id; aborting fail-closed.");
                    resolvedAuthorId = remoteAvatar.AuthorId;
                }

                var guardResult = KaihenAutoUploadGuard.Evaluate(
                    options,
                    isLoggedIn,
                    currentUserId,
                    resolvedAuthorId,
                    faceEmoCount,
                    writerLockHeld,
                    uploadInProgress,
                    selectionId,
                    platform,
                    blueprintId,
                    outputSha256);
                enforcedVisibility = guardResult.enforced_visibility;

                if (guardResult.dry_run) {
                    WriteAutoUploadResult(resultPath, guardResult);
                    Debug.Log("KaihenFactory: [DRY-RUN] All auto-upload guards passed; skipping VRCSDK BuildAndUpload. selection_id=" + selectionId + " visibility=" + enforcedVisibility);
                    if (Application.isBatchMode) EditorApplication.Exit(0);
                    return;
                }

                // Real upload path requires VRChat SDK Avatar Builder API on an initialized Control Panel.
                if (!VRCSdkControlPanel.TryGetBuilder<VRC.SDK3A.Editor.IVRCSdkAvatarBuilderApi>(out var builder))
                    throw new InvalidOperationException("VRChat SDK Control Panel / IVRCSdkAvatarBuilderApi is unavailable. Open the Control Panel and sign in manually.");

                var vrcAvatar = new VRC.SDKBase.Editor.Api.VRCAvatar {
                    Name = setting.avatarName,
                    ReleaseStatus = enforcedVisibility,
                    ID = blueprintId,
                    AuthorId = currentUserId,
                };
                await builder.BuildAndUpload(prefabRoot, vrcAvatar, null, System.Threading.CancellationToken.None);

                WriteAutoUploadResult(resultPath, new AutoUploadGuardResult {
                    allowed = true,
                    dry_run = false,
                    enforced_visibility = enforcedVisibility,
                    selection_id = selectionId,
                    platform = platform,
                    blueprint_id = blueprintId,
                    output_sha256 = outputSha256,
                    reason = "upload_succeeded",
                });
                Debug.Log("KaihenFactory: Auto-upload finished for selection_id=" + selectionId + " platform=" + platform + " visibility=" + enforcedVisibility);
                if (Application.isBatchMode) EditorApplication.Exit(0);
            } catch (Exception ex) {
                WriteAutoUploadResult(resultPath, new AutoUploadGuardResult {
                    allowed = false,
                    dry_run = options.dry_run,
                    enforced_visibility = enforcedVisibility,
                    selection_id = selectionId,
                    platform = platform,
                    blueprint_id = blueprintId,
                    output_sha256 = outputSha256,
                    reason = ex.Message,
                });
                Debug.LogError("KaihenFactory: Auto-upload failed closed: " + ex.Message);
                if (Application.isBatchMode) EditorApplication.Exit(1);
            }
        }

        static void WriteAutoUploadResult(string resultPath, AutoUploadGuardResult result) {
            if (string.IsNullOrEmpty(resultPath)) return;
            try {
                File.WriteAllText(resultPath, JsonUtility.ToJson(result, true));
            } catch (Exception writeEx) {
                Debug.LogError("KaihenFactory: Failed to write auto-upload result file '" + resultPath + "': " + writeEx.Message);
            }
        }

        static string GetArg(string[] args, string name) {
            for (var i = 0; i < args.Length - 1; i++) {
                if (string.Equals(args[i], name, StringComparison.Ordinal))
                    return args[i + 1];
            }
            return null;
        }

        static int CountFaceEmoEditorOnlyComponents(GameObject root) {
            if (root == null) return 0;
            var count = 0;
            foreach (var mb in root.GetComponentsInChildren<MonoBehaviour>(true)) {
                if (mb == null) continue;
                var typeName = mb.GetType().Name;
                if (typeName == "FaceEmoLauncherComponent" ||
                    typeName == "MenuRepositoryComponent" ||
                    typeName == "RestorationCheckpoint") {
                    count++;
                }
            }
            return count;
        }

        [MenuItem("Tools/KaihenFactory/Select pending CAU settings")]
        static void SelectPendingUploads() {
            try {
                var root = Directory.GetParent(Application.dataPath).FullName;
                var manifestPath = ReviewSelectionManifestPath(root);
                if (!File.Exists(manifestPath))
                    throw new InvalidOperationException("送信対象が選択されていません。GUIで送信するコーデを1件以上選んでください。");
                var path = Path.Combine(root, "Library/KaihenFactory/catalog.json");
                if (!File.Exists(path))
                    throw new InvalidOperationException("Refresh the KaihenFactory catalog first");
                var catalogTime = File.GetLastWriteTimeUtc(path);
                var catalogBytes = File.ReadAllBytes(path);
                var catalogText = Encoding.UTF8.GetString(catalogBytes);
                if (catalogText.Length > 0 && catalogText[0] == '\uFEFF') catalogText = catalogText.Substring(1);
                var catalog = JsonUtility.FromJson<UploadCatalog>(catalogText);
                if (catalog == null || catalog.schema_version != 1 || catalog.uploads == null)
                    throw new InvalidOperationException("Refresh the KaihenFactory catalog first");
                var manifest = JsonUtility.FromJson<ReviewSelectionManifest>(File.ReadAllText(manifestPath));
                var selectedIds = KaihenReviewSelection.Validate(manifest, catalog.uploads, BytesSha256(catalogBytes));
                var selectedSet = new HashSet<string>(selectedIds, StringComparer.Ordinal);

                // A CAU setting may enable several platforms. Do not auto-select
                // a partially uploaded setting, because CAU could upload an
                // already confirmed platform again. Review that setting manually.
                var groups = catalog.uploads
                    .Where(row => row != null && !string.IsNullOrEmpty(row.selection_id))
                    .GroupBy(row => row.selection_id)
                    .ToList();
                var readyGroups = groups.Where(group => group.All(row => row.state == "cau_registered")).ToList();
                var readyIds = new HashSet<string>(readyGroups.Select(g => g.Key), StringComparer.Ordinal);
                var selectedGroups = readyGroups.Where(group => selectedSet.Contains(group.Key)).ToList();
                if (selectedGroups.Count != selectedIds.Count)
                    throw new InvalidOperationException("選択したコーデは送信対象ではなくなりました。再同期して選び直してください。");
                var reviewRequiredCount = groups.Count(g => !readyIds.Contains(g.Key) && g.Any(r => r.state == "upload_review_required"));
                var dismissedCount = groups.Count(g => !readyIds.Contains(g.Key) && g.Any(r => r.state == "dismissed"));
                var otherSkippedCount = groups.Count - readyGroups.Count - reviewRequiredCount - dismissedCount;
                var notSelectedCount = readyGroups.Count - selectedGroups.Count;

                // Only block when newer .kaihenfactory history invalidates a selected cau_registered row;
                // unrelated draft requests or events trigger direct asset invariant validation + Console warning.
                var historyChanged = false;
                foreach (var name in new[] { "requests", "results", "events" }) {
                    var dir = Path.Combine(root, ".kaihenfactory", name);
                    if (!Directory.Exists(dir)) continue;
                    if (Directory.GetLastWriteTimeUtc(dir) > catalogTime) historyChanged = true;
                    foreach (var f in Directory.EnumerateFiles(dir, "*.json")) {
                        if (File.GetLastWriteTimeUtc(f) <= catalogTime) continue;
                        historyChanged = true;
                        var fileId = Path.GetFileNameWithoutExtension(f);
                        HistoryRef hr = null;
                        try {
                            hr = JsonUtility.FromJson<HistoryRef>(File.ReadAllText(f));
                        } catch {
                            hr = null;
                        }
                        if (hr == null)
                            throw new InvalidOperationException("History has changed. Refresh the KaihenFactory catalog first.");
                        var affectsSelected =
                            (name == "results" && (selectedSet.Contains(fileId) || (!string.IsNullOrEmpty(hr.selection_id) && selectedSet.Contains(hr.selection_id)))) ||
                            (name == "requests" && ((!string.IsNullOrEmpty(hr.supersedes_selection_id) && selectedSet.Contains(hr.supersedes_selection_id)) ||
                                                    (!string.IsNullOrEmpty(hr.selection_id) && selectedSet.Contains(hr.selection_id)))) ||
                            (name == "events" && !string.IsNullOrEmpty(hr.selection_id) && selectedSet.Contains(hr.selection_id));
                        if (affectsSelected)
                            throw new InvalidOperationException("History changed for a selected pending CAU avatar. Refresh the KaihenFactory catalog first.");
                    }
                }

                var loadedSettings = new List<AvatarUploadSetting>();
                var loadedPaths = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                var readyLabels = new List<string>();
                foreach (var group in selectedGroups) {
                    var row = group.First();
                    if (!Guid.TryParseExact(row.selection_id, "D", out _) ||
                        row.upload_setting_id != SettingDirectory + "/" + row.selection_id + ".asset")
                        throw new InvalidOperationException("Invalid pending setting; refresh the catalog");
                    var setting = AssetDatabase.LoadAssetAtPath<AvatarUploadSetting>(row.upload_setting_id);
                    var input = ResolveUpload(setting);
                    if (input.result.output_prefab_guid != row.output_prefab_guid)
                        throw new InvalidOperationException("Pending output changed; refresh the catalog");
                    if (!string.IsNullOrEmpty(input.result.output_sha256) &&
                        FileSha256(Path.Combine(root, input.path)) != input.result.output_sha256)
                        throw new InvalidOperationException("Pending output changed; refresh the catalog");
                    if (!string.IsNullOrEmpty(input.result.setting_sha256) &&
                        FileSha256(Path.Combine(root, row.upload_setting_id)) != input.result.setting_sha256)
                        throw new InvalidOperationException("Pending CAU setting changed; refresh the catalog");
                    if (loadedPaths.Add(row.upload_setting_id)) {
                        loadedSettings.Add(setting);
                        var displayName = !string.IsNullOrWhiteSpace(setting.avatarName)
                            ? setting.avatarName.Trim()
                            : (row.avatar_name ?? "").Trim();
                        if (string.IsNullOrWhiteSpace(displayName))
                            throw new InvalidOperationException("選択したコーデのアバター名が未設定です。再同期して選び直してください。");
                        var platformLabel = string.Join("/", group
                            .Select(r => (r.platform ?? "").Trim().ToUpperInvariant())
                            .Distinct().OrderBy(p => p, StringComparer.Ordinal));
                        readyLabels.Add($"{displayName} [{platformLabel}]");
                    }
                }

                if (loadedSettings.Count == 0 || loadedSettings.Count != selectedIds.Count)
                    throw new InvalidOperationException("選択した送信対象がCAU準備完了ではありません。再同期して選び直してください。");

                if (historyChanged) {
                    Debug.LogWarning("KaihenFactory: .kaihenfactory history changed after catalog sync (unrelated drafts/events). Verified all selected cau_registered asset GUID/SHA invariants; refresh catalog when convenient.");
                }

                var settingDiskDir = Path.Combine(root, SettingDirectory);
                var unloadedAssetCount = Directory.Exists(settingDiskDir)
                    ? Directory.EnumerateFiles(settingDiskDir, "*.asset")
                        .Count(f => !loadedPaths.Contains(SettingDirectory + "/" + Path.GetFileName(f)))
                    : 0;

                EnsureControlPanelOpen();
                PopulateCauWindow(loadedSettings.ToArray());
                Selection.objects = loadedSettings.Cast<UnityEngine.Object>().ToArray();

                Debug.Log(
                    $"KaihenFactory: Loaded {loadedSettings.Count} selected cau_registered setting(s) into Continuous Avatar Uploader: " +
                    $"{string.Join(", ", readyLabels)}. Skipped from CAU: not_selected={notSelectedCount}, upload_review_required={reviewRequiredCount}, " +
                    $"dismissed={dismissedCount}, other={otherSkippedCount} " +
                    $"(unloaded .asset files kept in {SettingDirectory}: {unloadedAssetCount}). " +
                    "Verify appearance/VRCSDK settings, then click 'Start Upload' in CAU manually.");

                var sceneAvatars = FindActiveSceneAvatarNames();
                if (sceneAvatars.Count > 0) {
                    Debug.LogWarning(
                        $"KaihenFactory: Active avatar(s) currently exist in the open Scene ({string.Join(", ", sceneAvatars.Take(5))}). " +
                        "VRChat SDK Builder displays Scene avatars rather than CAU settings; upload via Continuous Avatar Uploader or right-click a setting -> 'KaihenFactory/Inspect in Scene for SDK Builder'.");
                }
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
                Debug.LogWarning(
                    "KaihenFactory: Opened generated avatar in Prefab Mode. Note: VRChat SDK -> Builder only inspects avatars placed in an open Scene (not Prefab Mode). " +
                    "Use 'Assets/KaihenFactory/Inspect in Scene for SDK Builder' for non-destructive Scene Builder inspection, or upload directly via Continuous Avatar Uploader.");
            } catch (Exception ex) {
                EditorUtility.DisplayDialog("KaihenFactory", ex.Message, "OK");
            }
        }

        [MenuItem("Assets/KaihenFactory/Inspect in Scene for SDK Builder", true)]
        static bool CanInspectInSceneForSdkBuilder() => CanOpenAvatar();

        [MenuItem("Assets/KaihenFactory/Inspect in Scene for SDK Builder")]
        static void InspectInSceneForSdkBuilder() {
            try {
                var setting = Selection.activeObject as AvatarUploadSetting;
                var input = ResolveUpload(setting);
                if (PrefabStageUtility.GetCurrentPrefabStage() != null) {
                    StageUtility.GoToMainStage();
                }
                ClearSceneInspectPreviews();
                var activeScene = EditorSceneManager.GetActiveScene();
                if (!activeScene.IsValid() || !activeScene.isLoaded)
                    throw new InvalidOperationException("No active loaded Scene available for SDK Builder inspection");

                var otherSceneAvatars = FindActiveSceneAvatarNames();
                var instance = PrefabUtility.InstantiatePrefab(input.prefab, activeScene) as GameObject;
                if (instance == null)
                    throw new InvalidOperationException("Could not instantiate generated avatar into Scene");

                var displayName = !string.IsNullOrWhiteSpace(setting.avatarName) ? setting.avatarName : input.prefab.name;
                instance.name = SceneInspectPrefix + displayName;
                // Keep the inspection copy non-destructive: Unity never serializes DontSaveInEditor objects into the scene file.
                instance.hideFlags = HideFlags.DontSaveInEditor | HideFlags.DontSaveInBuild;
                Selection.activeGameObject = instance;
                SceneView.FrameLastActiveSceneView();
                EnsureControlPanelOpen();

                if (otherSceneAvatars.Count > 0) {
                    Debug.LogWarning(
                        $"KaihenFactory: Other active avatar(s) exist in the current Scene ({string.Join(", ", otherSceneAvatars.Take(5))}). " +
                        $"In VRChat SDK -> Builder, select '{instance.name}' from the Selected Avatar dropdown so stale scene avatars are not confused with this generated avatar.");
                }
                Debug.Log(
                    $"KaihenFactory: Placed temporary non-destructive inspection copy '{instance.name}' (DontSaveInEditor; will not be saved to Scene). " +
                    "Run 'Tools/KaihenFactory/Clear Scene Inspect Preview' to remove it anytime.");
            } catch (Exception ex) {
                EditorUtility.DisplayDialog("KaihenFactory", ex.Message, "OK");
            }
        }

        [MenuItem("Tools/KaihenFactory/Clear Scene Inspect Preview")]
        static void ClearSceneInspectPreviewsMenu() {
            var removed = ClearSceneInspectPreviews();
            Debug.Log(removed > 0
                ? $"KaihenFactory: Removed {removed} temporary Scene inspection preview object(s)."
                : "KaihenFactory: No temporary Scene inspection preview objects found.");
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
                attempt_id = result.attempt_id,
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

        static bool TryResolveUniqueChild(GameObject scope, string targetPath, bool allowSelf, out Transform resolved) {
            resolved = null;
            if (scope == null || string.IsNullOrWhiteSpace(targetPath)) return false;
            var normalized = targetPath.Replace('\\', '/').Trim('/');
            if (allowSelf && (normalized == "." || string.Equals(normalized, scope.name, StringComparison.Ordinal))) {
                resolved = scope.transform;
                return true;
            }
            var direct = scope.transform.Find(normalized);
            if (direct != null && (allowSelf || direct != scope.transform)) {
                resolved = direct;
                return true;
            }
            var matches = scope.GetComponentsInChildren<Transform>(true)
                .Where(t => (allowSelf || t != scope.transform) && string.Equals(t.name, normalized, StringComparison.Ordinal))
                .ToArray();
            if (matches.Length == 1) {
                resolved = matches[0];
                return true;
            }
            if (matches.Length > 1)
                throw new InvalidOperationException($"Modification target is ambiguous under '{scope.name}'; specify relative path: {targetPath}");
            return false;
        }

        static Transform ResolveUniqueChild(GameObject scope, string targetPath, bool allowSelf) {
            if (string.IsNullOrWhiteSpace(targetPath))
                throw new InvalidOperationException("Empty modification target path");
            if (TryResolveUniqueChild(scope, targetPath, allowSelf, out var tr)) return tr;
            throw new InvalidOperationException($"Modification target not found under '{scope.name}': {targetPath}");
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

        static void ApplyModBaseRemoveObjects(GameObject scope, IEnumerable<string> targets, List<string> appliedPaths) {
            if (targets == null) return;
            var seen = new HashSet<string>(StringComparer.Ordinal);
            foreach (var raw in targets) {
                if (string.IsNullOrWhiteSpace(raw)) continue;
                if (!TryResolveUniqueChild(scope, raw, allowSelf: false, out var tr)) continue;
                tr.gameObject.SetActive(false);
                EditorUtility.SetDirty(tr.gameObject);
                var rel = AnimationUtility.CalculateTransformPath(tr, scope.transform);
                var key = string.IsNullOrEmpty(rel) ? tr.gameObject.name : rel;
                if (seen.Add(key)) appliedPaths.Add(key);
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

        static void ApplyOverrides(
            GameObject root, Job job, Dictionary<Material, Material> cowMaterials, List<string> createdAssets,
            IEnumerable<GameObject> attachedOutfits = null) {
            if (job.overrides == null || job.overrides.Length == 0) return;
            var outfitList = (attachedOutfits ?? Array.Empty<GameObject>()).Where(o => o != null).ToArray();
            bool IsInsideAnyOutfit(Transform tr) => outfitList.Any(o => tr.IsChildOf(o.transform));
            var matFolder = MaterialDirectory + "/" + OutputName(job);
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
                        if (candidates.Length > 1) {
                            var nonHelper = candidates.Where(r => !IsHelperRenderer(r)).ToArray();
                            if (nonHelper.Length == 1) {
                                candidates = nonHelper;
                            } else if (nonHelper.Length > 1) {
                                var active = nonHelper.Where(r => r.gameObject.activeInHierarchy).ToArray();
                                if (active.Length == 1) {
                                    candidates = active;
                                } else if (active.Length > 1) {
                                    var nonOutfit = active.Where(r => !IsInsideAnyOutfit(r.transform)).ToArray();
                                    if (nonOutfit.Length == 1) {
                                        candidates = nonOutfit;
                                    } else if (nonOutfit.Length > 1) {
                                        var bodySmrs = nonOutfit.Where(HasChestOrShrinkBlendshape).ToArray();
                                        if (bodySmrs.Length == 1) {
                                            candidates = bodySmrs;
                                        } else if (bodySmrs.Length > 1) {
                                            var namedBody = bodySmrs
                                                .Where(r => r.name.IndexOf("body", StringComparison.OrdinalIgnoreCase) >= 0)
                                                .ToArray();
                                            if (namedBody.Length == 1) candidates = namedBody;
                                        }
                                    }
                                }
                            }
                        }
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

        // Preserve valid author-supplied MA configuration. When MA/Merge Armature is
        // absent or incomplete (for example an outfit with only BlendshapeSync),
        // invoke MA's official Setup Outfit so NDMF can merge the armature reliably.
        static bool HasValidMergeArmature(GameObject root, GameObject outfit, out List<nadena.dev.modular_avatar.core.ModularAvatarMergeArmature> mergers) {
            mergers = outfit.GetComponentsInChildren<nadena.dev.modular_avatar.core.ModularAvatarMergeArmature>(true)
                .Where(m => m != null).ToList();
            if (mergers.Count == 0) return false;
            foreach (var merger in mergers) {
                var target = merger.mergeTargetObject;
                if (target == null || !target.transform.IsChildOf(root.transform) ||
                    target.transform.IsChildOf(outfit.transform))
                    return false;
                var mapping = merger.GetBonesMapping();
                if (mapping == null || mapping.Count == 0)
                    return false;
            }
            return true;
        }

        static void ApplyOutfit(GameObject root, GameObject outfit) {
            if (HasValidMergeArmature(root, outfit, out _)) return;

            var hasVrcFury = outfit.GetComponentsInChildren<Component>(true).Any(c => c != null &&
                (c.GetType().Namespace?.StartsWith("VF.", StringComparison.Ordinal) == true ||
                 c.GetType().FullName == "VRCFury"));
            if (hasVrcFury) return;

            var baseAnimator = root.GetComponent<Animator>();
            var avatarHips = baseAnimator != null && baseAnimator.isHuman
                ? baseAnimator.GetBoneTransform(HumanBodyBones.Hips) : null;
            var hasDescriptor = Components(root, DescriptorType).Any(c => c != null && c.gameObject == root);
            if (avatarHips == null || !hasDescriptor)
                throw new InvalidOperationException("Modular Avatar Setup Outfit requires a humanoid avatar with root descriptor");

            var hasSkinnedMesh = outfit.GetComponentsInChildren<SkinnedMeshRenderer>(true).Length > 0;
            var outfitAnimator = outfit.GetComponent<Animator>();
            // Rigid props (e.g. an FBX parasol with a generic Animator) have no bones to merge.
            if (!hasSkinnedMesh && (outfitAnimator == null || !outfitAnimator.isHuman)) return;

            if (outfitAnimator != null && outfitAnimator.isHuman) {
                var hips = outfitAnimator.GetBoneTransform(HumanBodyBones.Hips);
                if (hips == null || hips.parent == outfit.transform || !hips.IsChildOf(outfit.transform))
                    throw new InvalidOperationException("Unsupported humanoid outfit hierarchy");
            } else {
                var hipsName = avatarHips.name;
                var hasCandidate = outfit.GetComponentsInChildren<Transform>(true).Any(t =>
                    t != null && t != outfit.transform && t.parent != outfit.transform &&
                    !string.IsNullOrEmpty(t.name) && t.name.IndexOf(hipsName, StringComparison.Ordinal) >= 0);
                if (!hasCandidate)
                    throw new InvalidOperationException("Unsupported humanoid outfit hierarchy");
            }

            nadena.dev.modular_avatar.core.editor.SetupOutfit.SetupOutfitUI(outfit);
            if (!HasValidMergeArmature(root, outfit, out var mergers) || mergers.Count == 0)
                throw new InvalidOperationException("Modular Avatar did not configure the outfit");
        }

        static bool HasExistingFaceEmoSetup(GameObject root) {
            const string faceEmoNamespace = "Suzuryg.FaceEmo";
            return root.GetComponentsInChildren<Component>(true).Any(c => c != null &&
                       (c.GetType().Namespace?.StartsWith(faceEmoNamespace, StringComparison.Ordinal) == true ||
                        c.GetType().FullName?.StartsWith(faceEmoNamespace + ".", StringComparison.Ordinal) == true)) ||
                   root.GetComponentsInChildren<Transform>(true).Any(t => t != null && t != root.transform &&
                       string.Equals(t.name, "FaceEmoPrefab", StringComparison.Ordinal));
        }

        // Face Emo must not create expression infrastructure for a body without
        // a head/face mesh. Requiring both a humanoid head bone and a skinned
        // mesh with blend shapes avoids treating props or headless bases as faces.
        static bool HasAvatarFace(GameObject root) {
            if (root == null) return false;
            var animator = root.GetComponentInChildren<Animator>(true);
            if (animator == null || !animator.isHuman) return false;
            var head = animator.GetBoneTransform(HumanBodyBones.Head);
            if (head == null) return false;
            return head.GetComponentsInChildren<SkinnedMeshRenderer>(true).Any(renderer =>
                renderer != null && renderer.sharedMesh != null && renderer.sharedMesh.blendShapeCount > 0);
        }

        static void WaitForUniqueFaceEmoGeneratedSlot() {
            var deadline = DateTime.UtcNow.AddSeconds(3);
            while (true) {
                var stamp = DateTime.Now.ToString("yyyyMMdd_HHmmss");
                var dir = "Assets/Suzuryg/FaceEmo/Generated/" + stamp;
                if (!AssetDatabase.IsValidFolder(dir) && !Directory.Exists(dir)) return;
                if (DateTime.UtcNow >= deadline)
                    throw new InvalidOperationException("FaceEmo generated asset directory is busy: " + dir);
                System.Threading.Thread.Sleep(50);
            }
        }

        static void AddFaceEmoSubAsset(UnityEngine.Object asset, UnityEngine.Object container, string name) {
            if (asset == null) return;
            asset.name = name;
            AssetDatabase.AddObjectToAsset(asset, container);
        }

        static int EnsureFaceEmoGeneratedNeutralMenuRecursive(
            UnityEngine.Object menuObject, HashSet<int> visited, bool insideNeutralFolder = false) {
            if (menuObject == null) return 0;
            if (!visited.Add(menuObject.GetInstanceID())) return 0;
            var serialized = new SerializedObject(menuObject);
            var controls = serialized.FindProperty("controls");
            if (controls == null || !controls.isArray) return 0;
            var matched = 0;
            var changed = false;
            var subMenus = new List<KeyValuePair<UnityEngine.Object, bool>>();
            for (var i = 0; i < controls.arraySize; i++) {
                var control = controls.GetArrayElementAtIndex(i);
                var parameter = control.FindPropertyRelative("parameter");
                var parameterNameProperty = parameter == null ? null : parameter.FindPropertyRelative("name");
                var parameterName = parameterNameProperty == null ? null : parameterNameProperty.stringValue;
                var value = control.FindPropertyRelative("value");
                var nameProperty = control.FindPropertyRelative("name");
                var controlName = nameProperty == null ? "" : (nameProperty.stringValue ?? "");
                if (string.Equals(parameterName, "SYNC_EM_EMOTE", StringComparison.Ordinal) &&
                    value != null && (insideNeutralFolder || Mathf.Approximately(value.floatValue, 0f))) {
                    matched++;
                    if (nameProperty == null)
                        throw new InvalidOperationException("FaceEmo generated Neutral menu control has no name field");
                    if (!string.Equals(nameProperty.stringValue, FaceEmoNeutralModeDisplayName, StringComparison.Ordinal)) {
                        nameProperty.stringValue = FaceEmoNeutralModeDisplayName;
                        changed = true;
                    }
                }
                var subMenu = control.FindPropertyRelative("subMenu");
                if (subMenu != null && subMenu.objectReferenceValue != null)
                    subMenus.Add(new KeyValuePair<UnityEngine.Object, bool>(
                        subMenu.objectReferenceValue,
                        insideNeutralFolder || string.Equals(controlName, FaceEmoNeutralModeDisplayName, StringComparison.Ordinal)));
            }
            if (changed) {
                serialized.ApplyModifiedPropertiesWithoutUndo();
                EditorUtility.SetDirty(menuObject);
            }
            foreach (var subMenu in subMenus)
                matched += EnsureFaceEmoGeneratedNeutralMenuRecursive(subMenu.Key, visited, subMenu.Value);
            return matched;
        }

        // Upstream Face Emo names the default-face branch from its absent animation
        // clip ("NoExpression"). Auto-initialization adds one Neutral default-face
        // mode so make that generated control display the real mode name: at the
        // emote-select root for Neutral-only, or inside the Neutral mode folder when
        // imported expression-pattern modes coexist with it.
        static void EnsureFaceEmoGeneratedNeutralMenu(GameObject rootObject) {
            var installer = rootObject == null ? null :
                rootObject.GetComponent<nadena.dev.modular_avatar.core.ModularAvatarMenuInstaller>();
            if (installer == null)
                throw new InvalidOperationException("FaceEmo generated menu installer is missing");
            var installerSerialized = new SerializedObject(installer);
            var menuProperty = installerSerialized.FindProperty("menuToAppend");
            var rootMenu = menuProperty == null ? null : menuProperty.objectReferenceValue;
            if (rootMenu == null)
                throw new InvalidOperationException("FaceEmo generated menuToAppend is missing");
            var matched = EnsureFaceEmoGeneratedNeutralMenuRecursive(rootMenu, new HashSet<int>());
            if (matched == 0)
                throw new InvalidOperationException("FaceEmo generated Neutral menu control was not found");
        }

        static void EnsureFaceEmoGeneratedFxParameters(GameObject rootObject) {
            var mergeAnimator = rootObject == null ? null :
                rootObject.GetComponent<nadena.dev.modular_avatar.core.ModularAvatarMergeAnimator>();
            var controller = mergeAnimator == null ? null : mergeAnimator.animator as AnimatorController;
            if (controller == null)
                throw new InvalidOperationException("FaceEmo generated FX controller is missing");
            var existing = new HashSet<string>(controller.parameters.Select(p => p.name), StringComparer.Ordinal);
            var added = 0;
            foreach (var parameterName in FaceEmoRestoredFxConditionParameters) {
                if (existing.Contains(parameterName)) continue;
                controller.AddParameter(new AnimatorControllerParameter {
                    name = parameterName,
                    type = AnimatorControllerParameterType.Bool,
                    defaultBool = false,
                });
                existing.Add(parameterName);
                added++;
            }
            if (added > 0) EditorUtility.SetDirty(controller);
        }

        sealed class FaceEmoSetupResult {
            public FaceEmoLauncherComponent Launcher;
            public FaceEmoProject Project;
            public AV3Setting Setting;
            public bool Preserved;
            public List<string> Warnings = new List<string>();
            public int ImportedModeCount;
            public int ImportedBranchCount;
            public int SourceGestureTransitionCount;
        }

        sealed class ExpressionPreviewCapture {
            public string face_preview_path = "";
            public string status = "unavailable";
            public string reason = "";
            public string[] skipped_reasons = Array.Empty<string>();
            public ExpressionPresetResult[] presets = Array.Empty<ExpressionPresetResult>();
        }

        sealed class FaceEmoModeEntry {
            public string id = "";
            public SerializableMode mode;
        }

        sealed class ResolvedExpressionBinding {
            public string kind = "";
            public string path = "";
            public string name = "";
            public float value;
            public bool enabled;
            public SkinnedMeshRenderer smr;
            public int shapeIndex = -1;
            public GameObject toggleObject;
        }

        const string FaceEmoNeutralModeDisplayName = "Neutral";
        static readonly string[] FaceEmoLauncherReferenceFields = {
            "AV3Setting", "ThumbnailSetting", "ExpressionEditorSetting",
            "HierarchyViewState", "MenuItemListViewState", "ViewSelection", "InspectorViewState",
        };
        // Face Emo 1.7.0 TemplateFxGenerator.RemoveParameters() removes these
        // booleans from the shipped templates while FxTemplate_Basic.controller
        // retains orphan transition docs that still name them. Restore the
        // definitions on generated FX so condition events resolve without
        // changing the generated layers, Write Defaults, or menu.
        static readonly string[] FaceEmoRestoredFxConditionParameters = {
            "CN_EMOTE_SELECT_PRIORITY_RIGHT",
            "CN_EMOTE_SELECT_ONLY_LEFT",
            "CN_EMOTE_SELECT_ONLY_RIGHT",
        };

        static string FaceEmoProjectSourcePath(UnityEngine.Object obj) {
            if (obj == null || !EditorUtility.IsPersistent(obj)) return null;
            var path = AssetDatabase.GetAssetPath(obj);
            if (string.IsNullOrEmpty(path) || !path.EndsWith(".asset", StringComparison.OrdinalIgnoreCase)) return null;
            path = path.Replace('\\', '/');
            var assets = AssetDatabase.LoadAllAssetsAtPath(path);
            if (assets == null || !assets.OfType<FaceEmoProject>().Any()) return null;
            return path;
        }

        static int RemapFaceEmoComponentReference(Component component, string fieldName, Dictionary<int, UnityEngine.Object> objectMap) {
            if (component == null) return 0;
            var serialized = new SerializedObject(component);
            var property = serialized.FindProperty(fieldName);
            if (property == null || property.propertyType != SerializedPropertyType.ObjectReference) return 0;
            var current = property.objectReferenceValue;
            if (current == null) return 0;
            if (!objectMap.TryGetValue(current.GetInstanceID(), out var replacement) || replacement == null) {
                if (FaceEmoProjectSourcePath(current) != null)
                    throw new InvalidOperationException("Unmapped existing FaceEmo project reference " + component.GetType().Name + "." + fieldName + ": " + AssetDatabase.GetAssetPath(current));
                return 0;
            }
            if (replacement == current) return 0;
            property.objectReferenceValue = replacement;
            serialized.ApplyModifiedPropertiesWithoutUndo();
            if (PrefabUtility.IsPartOfPrefabInstance(component))
                PrefabUtility.RecordPrefabInstancePropertyModifications(component);
            return 1;
        }

        // Existing Face Emo settings must stay intact while the saved Variant becomes
        // self-contained: copy the referenced FaceEmoProject asset into the selection's
        // owned folder, remap component references to the copy, and leave the user's
        // source project asset untouched. The post-save sync then aligns the copy's
        // AV3Setting.TargetAvatarPath with the saved Variant root name.
        static FaceEmoSetupResult PreserveExistingFaceEmoSetup(GameObject root, string selectionId, List<string> createdAssets) {
            var launchers = root.GetComponentsInChildren<FaceEmoLauncherComponent>(true).Where(c => c != null).ToList();
            var repos = root.GetComponentsInChildren<MenuRepositoryComponent>(true).Where(c => c != null).ToList();
            var checkpoints = root.GetComponentsInChildren<RestorationCheckpoint>(true).Where(c => c != null).ToList();
            var referenced = new List<UnityEngine.Object>();
            foreach (var launcher in launchers) {
                referenced.Add(launcher.AV3Setting);
                referenced.Add(launcher.ThumbnailSetting);
                referenced.Add(launcher.ExpressionEditorSetting);
                referenced.Add(launcher.HierarchyViewState);
                referenced.Add(launcher.MenuItemListViewState);
                referenced.Add(launcher.ViewSelection);
                referenced.Add(launcher.InspectorViewState);
            }
            foreach (var repo in repos) referenced.Add(repo.SerializableMenu);
            foreach (var checkpoint in checkpoints) referenced.Add(checkpoint.LatestBackup);
            var sourcePaths = referenced.Where(o => o != null)
                .Select(FaceEmoProjectSourcePath).Where(p => p != null)
                .Distinct(StringComparer.Ordinal).OrderBy(p => p, StringComparer.Ordinal).ToList();
            if (sourcePaths.Count == 0) {
                Debug.Log("KaihenFactory: Existing Face Emo setup has no persistent FaceEmoProject asset; leaving references unchanged for fail-closed precheck.");
                return new FaceEmoSetupResult { Launcher = launchers.FirstOrDefault(), Preserved = true };
            }
            var sourceSetting = launchers.Select(l => l.AV3Setting).FirstOrDefault(s => s != null);
            var objectMap = new Dictionary<int, UnityEngine.Object>();
            Folder("Assets/KaihenFactory/FaceEmo");
            var faceEmoFolderName = string.IsNullOrWhiteSpace(root.name) ? selectionId : root.name;
            var projectFolder = "Assets/KaihenFactory/FaceEmo/" + faceEmoFolderName;
            Folder(projectFolder);
            createdAssets.Add(projectFolder);
            for (var i = 0; i < sourcePaths.Count; i++) {
                var sourcePath = sourcePaths[i];
                var destPath = projectFolder + "/" + (i == 0 ? "FaceEmoProject.asset" : "FaceEmoProject_" + (i + 1) + ".asset");
                if (!string.Equals(sourcePath, destPath, StringComparison.OrdinalIgnoreCase)) {
                    if (File.Exists(destPath) || AssetDatabase.LoadMainAssetAtPath(destPath) != null)
                        throw new InvalidOperationException("FaceEmo project copy destination already exists: " + destPath);
                    if (!AssetDatabase.CopyAsset(sourcePath, destPath))
                        throw new InvalidOperationException("Failed to copy existing FaceEmo project: " + sourcePath + " -> " + destPath);
                    AssetDatabase.ImportAsset(destPath, ImportAssetOptions.ForceSynchronousImport);
                }
                var sourceAssets = AssetDatabase.LoadAllAssetsAtPath(sourcePath) ?? Array.Empty<UnityEngine.Object>();
                var copiedAssets = AssetDatabase.LoadAllAssetsAtPath(destPath) ?? Array.Empty<UnityEngine.Object>();
                var copiedByLocalId = new Dictionary<long, UnityEngine.Object>();
                foreach (var ca in copiedAssets) {
                    if (ca == null) continue;
                    if (AssetDatabase.TryGetGUIDAndLocalFileIdentifier(ca, out _, out long localId) &&
                        !copiedByLocalId.ContainsKey(localId))
                        copiedByLocalId[localId] = ca;
                }
                var usedCopyIds = new HashSet<int>();
                foreach (var sa in sourceAssets) {
                    if (sa == null) continue;
                    UnityEngine.Object match = null;
                    long sourceLocalId = 0;
                    var hasSourceId = AssetDatabase.TryGetGUIDAndLocalFileIdentifier(sa, out _, out sourceLocalId);
                    if (hasSourceId && copiedByLocalId.TryGetValue(sourceLocalId, out var byId) &&
                        byId != null && !usedCopyIds.Contains(byId.GetInstanceID())) {
                        match = byId;
                    }
                    if (match == null) {
                        match = copiedAssets.FirstOrDefault(ca => ca != null && !usedCopyIds.Contains(ca.GetInstanceID()) &&
                            ca.GetType() == sa.GetType() && string.Equals(ca.name, sa.name, StringComparison.Ordinal));
                    }
                    if (match == null)
                        throw new InvalidOperationException("Existing FaceEmo project copy lost object " + sa.GetType().Name + " '" + sa.name + "' (localFileID " + sourceLocalId + ") from " + sourcePath);
                    usedCopyIds.Add(match.GetInstanceID());
                    objectMap[sa.GetInstanceID()] = match;
                }
            }
            var remapped = 0;
            foreach (var launcher in launchers) {
                foreach (var field in FaceEmoLauncherReferenceFields)
                    remapped += RemapFaceEmoComponentReference(launcher, field, objectMap);
            }
            foreach (var repo in repos) remapped += RemapFaceEmoComponentReference(repo, "SerializableMenu", objectMap);
            foreach (var checkpoint in checkpoints) remapped += RemapFaceEmoComponentReference(checkpoint, "LatestBackup", objectMap);
            AV3Setting copiedSetting = null;
            FaceEmoProject copiedProject = null;
            if (sourceSetting != null && objectMap.TryGetValue(sourceSetting.GetInstanceID(), out var mappedSetting))
                copiedSetting = mappedSetting as AV3Setting;
            if (copiedSetting != null) {
                var settingPath = AssetDatabase.GetAssetPath(copiedSetting);
                copiedProject = AssetDatabase.LoadAllAssetsAtPath(settingPath).OfType<FaceEmoProject>().FirstOrDefault();
            }
            if (copiedSetting == null)
                throw new InvalidOperationException("Copied existing FaceEmo project is missing its AV3Setting subasset");
            if (copiedProject == null)
                throw new InvalidOperationException("Copied existing FaceEmo project is missing its FaceEmoProject main asset");
            PageFaceEmoPreservedExpressionMenu(launchers.FirstOrDefault(l => l != null));
            EditorUtility.SetDirty(copiedProject);
            EditorUtility.SetDirty(copiedSetting);
            AssetDatabase.SaveAssets();
            Debug.Log("KaihenFactory: Existing Face Emo setup preserved; copied FaceEmoProject to " + projectFolder + " (remapped " + remapped + " reference(s)).");
            return new FaceEmoSetupResult {
                Launcher = launchers.FirstOrDefault(),
                Project = copiedProject,
                Setting = copiedSetting,
                Preserved = true,
            };
        }

        sealed class FaceEmoImportOutcome {
            public int SourceGestureTransitionCount;
            public int ImportedModeCount;
            public int ImportedBranchCount;
            public List<string> Warnings = new List<string>();
        }

        static object GetFaceEmoReflectedMember(object target, string name) {
            if (target == null || string.IsNullOrEmpty(name)) return null;
            var type = target.GetType();
            var field = type.GetField(name, BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance);
            if (field != null) return field.GetValue(target);
            var property = type.GetProperty(name, BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance);
            return property != null && property.CanRead ? property.GetValue(target, null) : null;
        }

        static AnimatorController GetFaceEmoSourceFxController(object descriptor) {
            var layers = GetFaceEmoReflectedMember(descriptor, "baseAnimationLayers") as IEnumerable;
            if (layers == null) return null;
            foreach (var layer in layers) {
                if (layer == null) continue;
                var typeValue = GetFaceEmoReflectedMember(layer, "type");
                if (typeValue == null) continue;
                int typeNumber;
                try {
                    typeNumber = Convert.ToInt32(typeValue);
                } catch {
                    continue;
                }
                if (typeNumber != 5) continue;
                var controller = GetFaceEmoReflectedMember(layer, "animatorController") as AnimatorController;
                if (controller != null) return controller;
            }
            return null;
        }

        static bool IsFaceEmoSourceGestureFaceTransition(
            AnimatorTransitionBase transition, List<BlendShape> faceShapes, MethodInfo isFaceMotion) {
            if (transition == null || transition.mute || transition.destinationState == null) return false;
            var conditions = transition.conditions;
            if (conditions == null || conditions.Length == 0) return false;
            var hasGestureCondition = false;
            foreach (var condition in conditions) {
                if (!string.Equals(condition.parameter, "GestureLeft", StringComparison.Ordinal) &&
                    !string.Equals(condition.parameter, "GestureRight", StringComparison.Ordinal))
                    continue;
                if (condition.mode != AnimatorConditionMode.Equals) continue;
                if (condition.threshold < 0f || condition.threshold > 7f) continue;
                if (Mathf.Abs(condition.threshold - Mathf.Round(condition.threshold)) > 0.001f) continue;
                hasGestureCondition = true;
                break;
            }
            if (!hasGestureCondition) return false;
            try {
                return (bool)isFaceMotion.Invoke(null, new object[] { transition.destinationState.motion, faceShapes });
            } catch (TargetInvocationException ex) {
                throw new InvalidOperationException("Face Emo 1.7.0 の ImportUtility.IsFaceMotion に失敗しました: " +
                    (ex.InnerException != null ? ex.InnerException.Message : ex.Message), ex.InnerException ?? ex);
            }
        }

        static void CountFaceEmoSourceStateMachineFaceGestureTransitions(
            AnimatorStateMachine stateMachine, List<BlendShape> faceShapes, MethodInfo isFaceMotion,
            HashSet<int> visitedStateMachines, ref int count) {
            if (stateMachine == null) return;
            var instanceId = stateMachine.GetInstanceID();
            if (!visitedStateMachines.Add(instanceId)) return;
            if (stateMachine.entryTransitions != null)
                foreach (var transition in stateMachine.entryTransitions)
                    if (IsFaceEmoSourceGestureFaceTransition(transition, faceShapes, isFaceMotion)) count++;
            if (stateMachine.anyStateTransitions != null)
                foreach (var transition in stateMachine.anyStateTransitions)
                    if (IsFaceEmoSourceGestureFaceTransition(transition, faceShapes, isFaceMotion)) count++;
            if (stateMachine.states != null)
                foreach (var childState in stateMachine.states) {
                    var state = childState.state;
                    if (state == null || state.transitions == null) continue;
                    foreach (var transition in state.transitions)
                        if (IsFaceEmoSourceGestureFaceTransition(transition, faceShapes, isFaceMotion)) count++;
                }
            if (stateMachine.stateMachines != null)
                foreach (var childMachine in stateMachine.stateMachines)
                    CountFaceEmoSourceStateMachineFaceGestureTransitions(
                        childMachine.stateMachine, faceShapes, isFaceMotion, visitedStateMachines, ref count);
        }

        static int CountFaceEmoSourceFaceGestureTransitions(
            AnimatorController controller, List<BlendShape> faceShapes, MethodInfo isFaceMotion) {
            if (controller == null || faceShapes == null || isFaceMotion == null) return 0;
            var count = 0;
            var visited = new HashSet<int>();
            if (controller.layers != null)
                foreach (var layer in controller.layers)
                    CountFaceEmoSourceStateMachineFaceGestureTransitions(
                        layer.stateMachine, faceShapes, isFaceMotion, visited, ref count);
            return count;
        }

        // VRChat leaves one of the eight controls on a Face Emo page for its
        // settings entry. Split imported expression branches into additional
        // Face Emo modes before serialization so every generated page stays
        // within the real menu capacity while preserving each branch.
        static int SplitFaceEmoExpressionModesForMenuLimit(
            Suzuryg.FaceEmo.Domain.Menu menu, List<IMode> importedModes) {
            var pageCapacity = DomainConstants.MenuItemNums - 1;
            if (pageCapacity < 1)
                throw new InvalidOperationException("Face Emo menu capacity is invalid");

            var addedPages = new List<string>();
            foreach (var mode in importedModes.ToArray()) {
                if (mode == null || mode.Branches == null) continue;
                var totalBranches = mode.Branches.Count;
                if (totalBranches <= pageCapacity) continue;

                var modeId = mode.GetId();
                var pageCount = (totalBranches + pageCapacity - 1) / pageCapacity;
                var originalOrder = menu.Registered.Order.ToList();
                var originalIndex = originalOrder.IndexOf(modeId);
                if (originalIndex < 0)
                    throw new InvalidOperationException("Face Emo imported mode is missing from the Registered menu");

                var continuationIds = new List<string>();
                for (var page = 1; page < pageCount; page++) {
                    if (!menu.CanAddMenuItemTo(Suzuryg.FaceEmo.Domain.Menu.RegisteredId))
                        throw new InvalidOperationException(
                            "Face Emo expression mode '" + mode.DisplayName + "' needs " + pageCount +
                            " pages for " + totalBranches + " expressions, but the Registered menu has no free page slots");

                    var start = page * pageCapacity;
                    var end = Math.Min(totalBranches, start + pageCapacity);
                    var continuationId = menu.CopyMode(modeId, Suzuryg.FaceEmo.Domain.Menu.RegisteredId);
                    for (var branch = menu.GetMode(continuationId).Branches.Count - 1; branch >= 0; branch--) {
                        if (branch < start || branch >= end)
                            menu.RemoveBranch(continuationId, branch);
                    }
                    menu.ModifyModeProperties(
                        continuationId,
                        displayName: mode.DisplayName + " " + (page + 1) + "/" + pageCount);
                    continuationIds.Add(continuationId);
                    importedModes.Add(menu.GetMode(continuationId));
                }

                for (var branch = totalBranches - 1; branch >= pageCapacity; branch--)
                    menu.RemoveBranch(modeId, branch);
                menu.ModifyModeProperties(modeId, displayName: mode.DisplayName + " 1/" + pageCount);
                menu.MoveMenuItem(
                    continuationIds,
                    Suzuryg.FaceEmo.Domain.Menu.RegisteredId,
                    originalIndex + 1);

                var preservedBranches = menu.GetMode(modeId).Branches.Count +
                    continuationIds.Sum(id => menu.GetMode(id).Branches.Count);
                if (preservedBranches != totalBranches)
                    throw new InvalidOperationException(
                        "Face Emo expression paging preserved " + preservedBranches + " of " + totalBranches + " expressions");

                addedPages.AddRange(continuationIds);
                Debug.Log(
                    "KaihenFactory: Face Emo expression menu paged '" + mode.DisplayName + "' into " +
                    pageCount + " pages with " + pageCapacity + " controls maximum; preserved " + totalBranches + " expressions.");
            }
            return addedPages.Count;
        }

        // Item #64: a preserved (copied) Face Emo setup can carry a Registered mode that an
        // older run generated before expression paging existed, so its ExpressionsMenu page
        // exceeds the VRChat limit. Page it through the same repository API a fresh import
        // uses. Only the copied project is changed, and no expression is removed.
        static int PageFaceEmoPreservedExpressionMenu(FaceEmoLauncherComponent launcher) {
            if (launcher == null) return 0;
            var installer = new FaceEmoInstaller(launcher.gameObject);
            var menuRepository = installer.Container.Resolve<IMenuRepository>();
            var menu = menuRepository.Load(string.Empty);
            if (menu == null || menu.Registered == null) return 0;
            var registeredModes = new List<IMode>();
            foreach (var id in menu.Registered.Order.ToList()) {
                var mode = menu.GetMode(id);
                if (mode != null) registeredModes.Add(mode);
            }
            var addedPages = SplitFaceEmoExpressionModesForMenuLimit(menu, registeredModes);
            if (addedPages > 0) {
                menuRepository.Save(string.Empty, menu, "KaihenFactory paged preserved Face Emo expression menu");
                Debug.Log("KaihenFactory: Existing Face Emo expression menu paged; added " + addedPages + " page(s), all expressions preserved.");
            }
            return addedPages;
        }

        static MethodInfo RequireFaceEmoMethod(
            Type type, string name, string role, BindingFlags flags, int parameterCount) {
            if (type == null)
                throw new InvalidOperationException("Face Emo 1.7.0 の " + role + " の型が見つかりません");
            var method = type.GetMethods(flags).FirstOrDefault(m =>
                string.Equals(m.Name, name, StringComparison.Ordinal) &&
                m.GetParameters().Length == parameterCount);
            if (method == null)
                throw new InvalidOperationException("Face Emo 1.7.0 の " + role + " (" + type.FullName + "." + name + ") が見つかりません");
            return method;
        }

        static string WaitForUniqueFaceEmoImportedSlot(MethodInfo getNewAssetDir) {
            var deadline = DateTime.UtcNow.AddSeconds(3);
            while (true) {
                string dir;
                try {
                    dir = (getNewAssetDir.Invoke(null, null) as string ?? "").Replace('\\', '/').TrimEnd('/');
                } catch (TargetInvocationException ex) {
                    throw new InvalidOperationException("Face Emo 1.7.0 の ImportUtility.GetNewAssetDir に失敗しました: " +
                        (ex.InnerException != null ? ex.InnerException.Message : ex.Message), ex.InnerException ?? ex);
                }
                if (string.IsNullOrEmpty(dir))
                    throw new InvalidOperationException("Face Emo 1.7.0 の ImportUtility.GetNewAssetDir が空のパスを返しました");
                if (!AssetDatabase.IsValidFolder(dir) && !Directory.Exists(dir)) return dir;
                if (DateTime.UtcNow >= deadline)
                    throw new InvalidOperationException("Face Emo 1.7.0 のインポート先ディレクトリが使用中です: " + dir);
                System.Threading.Thread.Sleep(50);
            }
        }

        // Item 300: use Face Emo 1.7.0's canonical existing-FX importer before the
        // Neutral mode is added. The imported pattern modes and their duplicated
        // face-difference clips are played after DEFAULT FACE, preserving original
        // gesture expressions instead of silently collapsing to Neutral-only.
        static FaceEmoImportOutcome ImportFaceEmoSourceFx(
            FaceEmoInstaller installer, MonoBehaviour descriptor, AV3Setting av3Setting,
            Suzuryg.FaceEmo.Domain.Menu menu, List<string> createdAssets) {
            var importerType = FindTypeInLoadedAssemblies("Suzuryg.FaceEmo.Detail.AV3.Importers.ExpressionImporter");
            if (importerType == null)
                throw new InvalidOperationException("Face Emo 1.7.0 の標準インポーター (Suzuryg.FaceEmo.Detail.AV3.Importers.ExpressionImporter) が見つかりません");
            var utilityType = FindTypeInLoadedAssemblies("Suzuryg.FaceEmo.Detail.AV3.Importers.ImportUtility");
            if (utilityType == null)
                throw new InvalidOperationException("Face Emo 1.7.0 のインポートユーティリティ (Suzuryg.FaceEmo.Detail.AV3.Importers.ImportUtility) が見つかりません");
            var localizationType = FindTypeInLoadedAssemblies("Suzuryg.FaceEmo.Detail.Localization.IReadOnlyLocalizationSetting");
            if (localizationType == null)
                throw new InvalidOperationException("Face Emo 1.7.0 のローカライズ設定インターフェース (IReadOnlyLocalizationSetting) が見つかりません");
            object localizationSetting;
            try {
                localizationSetting = installer.Container.Resolve(localizationType);
            } catch (Exception ex) {
                throw new InvalidOperationException("Face Emo 1.7.0 のローカライズ設定を解決できません: " + ex.Message, ex);
            }
            if (localizationSetting == null)
                throw new InvalidOperationException("Face Emo 1.7.0 のローカライズ設定を解決できません");
            var getAllFaceShapesMethod = RequireFaceEmoMethod(
                utilityType, "GetAllFaceBlendShapeValues", "表情BlendShape取得",
                BindingFlags.Public | BindingFlags.Static, 4);
            var isFaceMotionMethod = RequireFaceEmoMethod(
                utilityType, "IsFaceMotion", "表情モーション判定",
                BindingFlags.Public | BindingFlags.Static, 2);
            var getNewAssetDirMethod = RequireFaceEmoMethod(
                utilityType, "GetNewAssetDir", "インポート先ディレクトリ取得",
                BindingFlags.Public | BindingFlags.Static, 0);
            var importOptionalClipsMethod = RequireFaceEmoMethod(
                importerType, "ImportOptionalClips", "オプションクリップ取り込み",
                BindingFlags.Public | BindingFlags.Instance, 1);
            var importExpressionPatternsMethod = RequireFaceEmoMethod(
                importerType, "ImportExpressionPatterns", "表情パターン取り込み",
                BindingFlags.Public | BindingFlags.Instance, 1);
            var forceBlinkDisableProperty = importerType.GetProperty("ForceBlinkDisable", BindingFlags.Public | BindingFlags.Instance);
            if (forceBlinkDisableProperty == null || !forceBlinkDisableProperty.CanWrite ||
                forceBlinkDisableProperty.PropertyType != typeof(bool))
                throw new InvalidOperationException("Face Emo 1.7.0 の ExpressionImporter.ForceBlinkDisable が見つかりません");
            var importerConstructor = importerType.GetConstructors(BindingFlags.Public | BindingFlags.Instance)
                .FirstOrDefault(c => {
                    var parameters = c.GetParameters();
                    return parameters.Length == 4 &&
                           parameters[0].ParameterType == typeof(Suzuryg.FaceEmo.Domain.Menu) &&
                           parameters[1].ParameterType == typeof(AV3Setting) &&
                           parameters[2].ParameterType == typeof(string) &&
                           parameters[3].ParameterType.IsAssignableFrom(localizationType);
                });
            if (importerConstructor == null)
                throw new InvalidOperationException("Face Emo 1.7.0 の ExpressionImporter コンストラクター (Menu, AV3Setting, string, IReadOnlyLocalizationSetting) が見つかりません");

            object faceShapeValues;
            try {
                faceShapeValues = getAllFaceShapesMethod.Invoke(null, new object[] { descriptor, av3Setting, false, true });
            } catch (TargetInvocationException ex) {
                throw new InvalidOperationException("Face Emo 1.7.0 の表情BlendShape取得に失敗しました: " +
                    (ex.InnerException != null ? ex.InnerException.Message : ex.Message), ex.InnerException ?? ex);
            }
            var faceShapes = new List<BlendShape>();
            if (faceShapeValues is IDictionary faceDictionary)
                foreach (var key in faceDictionary.Keys)
                    if (key is BlendShape blendShape) faceShapes.Add(blendShape);
            var sourceFxController = GetFaceEmoSourceFxController(descriptor);
            var sourceTransitionCount = CountFaceEmoSourceFaceGestureTransitions(
                sourceFxController, faceShapes, isFaceMotionMethod);

            var importedDir = WaitForUniqueFaceEmoImportedSlot(getNewAssetDirMethod);
            var importedParent = Path.GetDirectoryName(importedDir).Replace('\\', '/');
            if (!string.IsNullOrEmpty(importedParent) &&
                !AssetDatabase.IsValidFolder(importedParent) && !Directory.Exists(importedParent))
                createdAssets.Add(importedParent);
            createdAssets.Add(importedDir);

            void PruneMissingImportedTracking() {
                foreach (var tracked in new[] { importedDir, importedParent }) {
                    if (string.IsNullOrEmpty(tracked)) continue;
                    if (!AssetDatabase.IsValidFolder(tracked) && !Directory.Exists(tracked))
                        createdAssets.Remove(tracked);
                }
            }
            try {
            object importer;
            try {
                importer = importerConstructor.Invoke(new object[] { menu, av3Setting, importedDir, localizationSetting });
            } catch (TargetInvocationException ex) {
                throw new InvalidOperationException("Face Emo 1.7.0 の ExpressionImporter を初期化できません: " +
                    (ex.InnerException != null ? ex.InnerException.Message : ex.Message), ex.InnerException ?? ex);
            }
            object optionalClips;
            try {
                optionalClips = importOptionalClipsMethod.Invoke(importer, new object[] { descriptor });
            } catch (TargetInvocationException ex) {
                throw new InvalidOperationException("Face Emo 1.7.0 の ImportOptionalClips に失敗しました: " +
                    (ex.InnerException != null ? ex.InnerException.Message : ex.Message), ex.InnerException ?? ex);
            }
            AnimationClip importedBlink = null;
            if (optionalClips != null) {
                var optionalType = optionalClips.GetType();
                var blinkField = optionalType.GetField("Item1");
                var mouthMorphCancelField = optionalType.GetField("Item2");
                importedBlink = blinkField != null ? blinkField.GetValue(optionalClips) as AnimationClip : null;
                if (mouthMorphCancelField != null) mouthMorphCancelField.GetValue(optionalClips);
            }
            forceBlinkDisableProperty.SetValue(importer, importedBlink != null, null);
            object importedPatternsObject;
            try {
                importedPatternsObject = importExpressionPatternsMethod.Invoke(importer, new object[] { descriptor });
            } catch (TargetInvocationException ex) {
                throw new InvalidOperationException("Face Emo 1.7.0 の ImportExpressionPatterns に失敗しました: " +
                    (ex.InnerException != null ? ex.InnerException.Message : ex.Message), ex.InnerException ?? ex);
            }
            var importedModes = new List<IMode>();
            if (importedPatternsObject is IEnumerable patternItems)
                foreach (var item in patternItems)
                    if (item is IMode mode) importedModes.Add(mode);
            var addedExpressionPages = SplitFaceEmoExpressionModesForMenuLimit(menu, importedModes);
            var importedModeCount = importedModes.Count;
            var importedBranchCount = 0;
            var importedAnimatedBranchCount = 0;
            foreach (var mode in importedModes) {
                if (mode.Branches == null) continue;
                importedBranchCount += mode.Branches.Count;
                foreach (var branch in mode.Branches) {
                    if (branch == null) continue;
                    if (branch.BaseAnimation != null || branch.LeftHandAnimation != null ||
                        branch.RightHandAnimation != null || branch.BothHandsAnimation != null)
                        importedAnimatedBranchCount++;
                }
            }
            if (sourceTransitionCount > 0 &&
                (importedModeCount == 0 || importedBranchCount == 0 || importedAnimatedBranchCount == 0))
                throw new InvalidOperationException(
                    "Face Emo 1.7.0 の標準インポーター (ImportExpressionPatterns) は、元FXにある表情用ジェスチャートランジション " +
                    sourceTransitionCount + " 件から有効な表情パターンを取り込めませんでした（取り込みモード " +
                    importedModeCount + " 件、ブランチ " + importedBranchCount +
                    " 件、アニメーション付きブランチ " + importedAnimatedBranchCount + " 件）。" +
                    "DEFAULT FACE による元の表情上書きを防ぐため、Neutralのみの自動初期化にはフォールバックしません。" +
                    "元FXの表情モーションとBlendShape名を確認してください。");

            var outcome = new FaceEmoImportOutcome {
                SourceGestureTransitionCount = sourceTransitionCount,
                ImportedModeCount = importedModeCount,
                ImportedBranchCount = importedBranchCount,
            };
            if (addedExpressionPages > 0)
                Debug.Log("KaihenFactory: Face Emo added " + addedExpressionPages + " expression pages; all imported branches were retained.");
            if (sourceTransitionCount > 0 && importedBranchCount < sourceTransitionCount) {
                outcome.Warnings.Add(
                    "Face Emo 1.7.0 の標準インポーターは元FXの表情用ジェスチャートランジション " +
                    sourceTransitionCount + " 件から " + importedBranchCount + " 件の表情ブランチを取り込みました。");
            }
            return outcome;
            } finally {
                PruneMissingImportedTracking();
            }
        }

        // FaceEmo is part of the core contract. Install its launcher, menu repository,
        // and generated MA menu/FX on every avatar with no existing FaceEmo setup.
        static FaceEmoSetupResult EnsureFaceEmoSetup(GameObject root, string selectionId, List<string> createdAssets) {
            if (!HasAvatarFace(root)) {
                Debug.Log("KaihenFactory: FaceEmo initialization skipped because the avatar has no humanoid head face mesh.");
                return null;
            }
            if (HasExistingFaceEmoSetup(root)) {
                Debug.Log("KaihenFactory: Existing FaceEmo setup preserved; automatic FaceEmo initialization skipped.");
                return PreserveExistingFaceEmoSetup(root, selectionId, createdAssets);
            }
            var descriptor = Components(root, DescriptorType)
                .FirstOrDefault(c => c != null && c.gameObject == root) as MonoBehaviour;
            if (descriptor == null)
                throw new InvalidOperationException("FaceEmo setup requires VRCAvatarDescriptor on avatar root");

            var objectName = "FaceEmo";
            for (var suffix = 1; root.transform.Find(objectName) != null; suffix++)
                objectName = "FaceEmo_" + suffix;
            var launcherObject = new GameObject(objectName);
            launcherObject.transform.SetParent(root.transform, false);
            launcherObject.transform.localPosition = Vector3.zero;
            launcherObject.transform.localRotation = Quaternion.identity;
            launcherObject.transform.localScale = Vector3.one;

            var installer = new FaceEmoInstaller(launcherObject);
            var launcher = launcherObject.GetComponent<FaceEmoLauncherComponent>();
            if (launcher == null || launcher.AV3Setting == null)
                throw new InvalidOperationException("FaceEmo launcher initialization failed");
            launcher.AV3Setting.TargetAvatar = descriptor;
            launcher.AV3Setting.TargetAvatarPath = "/" + root.name;

            var menuRepository = installer.Container.Resolve<IMenuRepository>();
            var menu = menuRepository.Load(string.Empty);
            var menuComponent = launcherObject.GetComponent<MenuRepositoryComponent>();
            if (menuComponent == null)
                throw new InvalidOperationException("FaceEmo menu repository initialization failed");
            // Item 300: import existing FX face-expression gestures with Face Emo
            // 1.7.0's canonical importer before registering the Neutral default-face
            // mode, so imported ExpressionPattern modes remain the default selection
            // and their clips play after DEFAULT FACE.
            var importOutcome = ImportFaceEmoSourceFx(
                installer, descriptor, launcher.AV3Setting, menu, createdAssets);
            // Item 235: leave a usable initial ExpressionsMenu. A registered
            // Neutral default-face mode uses Face Emo's normal ChangeDefaultFace
            // path (safe avatar face-blendshape reset via the DEFAULT FACE layer)
            // instead of an empty Registered list. The repository Save API keeps
            // the SerializableMenu shape identical to Face Emo's own editor.
            var neutralModeId = menu.AddMode(Suzuryg.FaceEmo.Domain.Menu.RegisteredId);
            menu.ModifyModeProperties(
                neutralModeId,
                changeDefaultFace: true,
                displayName: FaceEmoNeutralModeDisplayName,
                useAnimationNameAsDisplayName: false);
            menuRepository.Save(string.Empty, menu, "KaihenFactory initial Neutral expression");
            var menuAsset = menuComponent.SerializableMenu;
            if (menuAsset == null || menuAsset.Registered == null || menuAsset.Unregistered == null)
                throw new InvalidOperationException("FaceEmo menu repository initialization failed");

            // Unity drops non-asset ScriptableObjects when a prefab/variant is saved,
            // so persist FaceEmo launcher/menu state as sub-assets before generation.
            Folder("Assets/KaihenFactory/FaceEmo");
            var faceEmoFolderName = string.IsNullOrWhiteSpace(root.name) ? selectionId : root.name;
            var projectFolder = "Assets/KaihenFactory/FaceEmo/" + faceEmoFolderName;
            Folder(projectFolder);
            createdAssets.Add(projectFolder);
            var project = ScriptableObject.CreateInstance<FaceEmoProject>();
            project.name = "FaceEmoProject";
            AssetDatabase.CreateAsset(project, projectFolder + "/FaceEmoProject.asset");
            AddFaceEmoSubAsset(launcher.AV3Setting, project, "AV3Setting");
            AddFaceEmoSubAsset(launcher.ExpressionEditorSetting, project, "ExpressionEditorSetting");
            AddFaceEmoSubAsset(launcher.ThumbnailSetting, project, "ThumbnailSetting");
            AddFaceEmoSubAsset(launcher.HierarchyViewState, project, "HierarchyViewState");
            AddFaceEmoSubAsset(launcher.MenuItemListViewState, project, "MenuItemListViewState");
            AddFaceEmoSubAsset(launcher.ViewSelection, project, "ViewSelection");
            AddFaceEmoSubAsset(launcher.InspectorViewState, project, "InspectorViewState");
            AddFaceEmoSubAsset(menuAsset, project, "SerializableMenu");
            // Persist Registered/Unregistered modes, groups, branches, and conditions
            // as nested sub-assets with the same asset layout Face Emo's own
            // MenuRepository.Export uses. Without isAsset:true the newly registered
            // Neutral mode would be dropped when the project asset serializes.
            menuAsset.Save(menu, isAsset: true);
            project.SerializableMenu = menuAsset;
            project.AV3Setting = launcher.AV3Setting;
            project.ExpressionEditorSetting = launcher.ExpressionEditorSetting;
            project.ThumbnailSetting = launcher.ThumbnailSetting;
            var checkpoint = launcherObject.GetComponent<RestorationCheckpoint>();
            if (checkpoint != null) {
                checkpoint.TargetAvatar = descriptor;
                checkpoint.LatestBackup = project;
                EditorUtility.SetDirty(checkpoint);
            }

            WaitForUniqueFaceEmoGeneratedSlot();
            var generatedDir = "Assets/Suzuryg/FaceEmo/Generated/" + DateTime.Now.ToString("yyyyMMdd_HHmmss");
            createdAssets.Add(generatedDir);
            try {
                installer.Container.Resolve<IFxGenerator>().Generate(menu, new HashSet<string>());
            } catch (Exception ex) {
                throw new InvalidOperationException("FaceEmo setup failed: " + ex.Message, ex);
            }
            EditorUtility.SetDirty(launcher);
            EditorUtility.SetDirty(menuComponent);
            EditorUtility.SetDirty(launcher.AV3Setting);
            EditorUtility.SetDirty(project);

            var generatedPrefab = launcher.AV3Setting.MARootObjectPrefab;
            if (generatedPrefab == null)
                throw new InvalidOperationException("FaceEmo did not generate FaceEmoPrefab");
            var generatedPrefabPath = AssetDatabase.GetAssetPath(generatedPrefab).Replace('\\', '/');
            if (string.IsNullOrEmpty(generatedPrefabPath))
                throw new InvalidOperationException("FaceEmo generated prefab path is empty");
            var prefabFolder = Path.GetDirectoryName(generatedPrefabPath).Replace('\\', '/');
            if (!string.IsNullOrEmpty(prefabFolder) &&
                prefabFolder.StartsWith("Assets/Suzuryg/FaceEmo/Prefabs/", StringComparison.Ordinal) &&
                !createdAssets.Contains(prefabFolder))
                createdAssets.Add(prefabFolder);
            // Keep rollback deletion dependency-safe: FaceEmoProject references
            // the generated prefab/folder, so record the project folder after
            // those dependencies. Reverse-order cleanup then deletes the saved
            // Variant, then FaceEmoProject, then FaceEmoPrefab, then generated
            // FX/menu assets.
            createdAssets.Remove(projectFolder);
            createdAssets.Add(projectFolder);

            var rootObject = root.transform.Find("FaceEmoPrefab")?.gameObject;
            if (rootObject == null ||
                rootObject.GetComponent<nadena.dev.modular_avatar.core.ModularAvatarMergeAnimator>() == null ||
                rootObject.GetComponent<nadena.dev.modular_avatar.core.ModularAvatarMenuInstaller>() == null ||
                rootObject.GetComponent<nadena.dev.modular_avatar.core.ModularAvatarParameters>() == null)
                throw new InvalidOperationException("FaceEmo generated components are incomplete");
            EnsureFaceEmoGeneratedNeutralMenu(rootObject);
            EnsureFaceEmoGeneratedFxParameters(rootObject);
            AssetDatabase.SaveAssets();
            return new FaceEmoSetupResult {
                Launcher = launcher,
                Project = project,
                Setting = launcher.AV3Setting,
                Warnings = importOutcome.Warnings ?? new List<string>(),
                ImportedModeCount = importOutcome.ImportedModeCount,
                ImportedBranchCount = importOutcome.ImportedBranchCount,
                SourceGestureTransitionCount = importOutcome.SourceGestureTransitionCount,
            };
        }

        // Issue #42: FaceEmo attaches editor-only components for menu editing,
        // backup, and restoration. VRChat SDK pre-upload validation rejects
        // these components on the avatar prefab. Call this only after
        // RenderExpressionPreviews completes so preview capture can still read
        // MenuRepositoryComponent, while FaceEmoProject.asset, FaceEmoPrefab,
        // and generated FX expression layers stay preserved.
        static int StripFaceEmoEditorComponents(GameObject root, List<string> warnings) {
            if (root == null) return 0;
            var removed = 0;
            foreach (var c in root.GetComponentsInChildren<FaceEmoLauncherComponent>(true)) {
                if (c != null) {
                    UnityEngine.Object.DestroyImmediate(c);
                    removed++;
                }
            }
            foreach (var c in root.GetComponentsInChildren<MenuRepositoryComponent>(true)) {
                if (c != null) {
                    UnityEngine.Object.DestroyImmediate(c);
                    removed++;
                }
            }
            foreach (var c in root.GetComponentsInChildren<RestorationCheckpoint>(true)) {
                if (c != null) {
                    UnityEngine.Object.DestroyImmediate(c);
                    removed++;
                }
            }
            var remainingLaunchers = root.GetComponentsInChildren<FaceEmoLauncherComponent>(true).Count(c => c != null);
            var remainingMenus = root.GetComponentsInChildren<MenuRepositoryComponent>(true).Count(c => c != null);
            var remainingCheckpoints = root.GetComponentsInChildren<RestorationCheckpoint>(true).Count(c => c != null);
            if (remainingLaunchers > 0 || remainingMenus > 0 || remainingCheckpoints > 0) {
                throw new InvalidOperationException(
                    "FaceEmo editor component removal incomplete: " +
                    $"FaceEmoLauncherComponent={remainingLaunchers}, " +
                    $"MenuRepositoryComponent={remainingMenus}, " +
                    $"RestorationCheckpoint={remainingCheckpoints}");
            }
            if (removed > 0 && warnings != null) {
                warnings.Add($"Removed {removed} FaceEmo editor-only component(s) before final prefab save (FaceEmoProject.asset, FaceEmoPrefab, and FX layers preserved).");
            }
            return removed;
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

        static string NormalizeBlendShapeKey(string raw) => KaihenBlendshape.NormalizeBlendShapeKey(raw);

        static bool IsExplicitBlendShapeOverride(
            OverrideSpec[] overrides, SkinnedMeshRenderer targetSmr, GameObject root, string shapeName) {
            if (overrides == null || overrides.Length == 0 || string.IsNullOrWhiteSpace(shapeName)) return false;
            var relPath = (targetSmr != null && root != null)
                ? AnimationUtility.CalculateTransformPath(targetSmr.transform, root.transform)
                : string.Empty;
            var smrName = targetSmr != null ? targetSmr.name : string.Empty;
            foreach (var ov in overrides) {
                if (ov == null || ov.kind != "blendshape" || string.IsNullOrWhiteSpace(ov.name)) continue;
                if (!KaihenBlendshape.NamesEquivalent(ov.name, shapeName)) continue;
                if (string.IsNullOrWhiteSpace(ov.target_path)) return true;
                var ovPath = ov.target_path.Replace('\\', '/').Trim('/');
                if (string.Equals(ovPath, relPath, StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(ovPath, smrName, StringComparison.OrdinalIgnoreCase)) {
                    return true;
                }
            }
            return false;
        }

        static bool HasShapePrefix(HashSet<string> names, string prefix) {
            foreach (var nm in names) {
                if (nm.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) return true;
            }
            return false;
        }

        static bool HasChestOrShrinkBlendshape(SkinnedMeshRenderer smr) {
            var mesh = smr?.sharedMesh;
            if (mesh == null) return false;
            if (mesh.GetBlendShapeIndex("(Wear bra)Breasts_Big") >= 0 ||
                mesh.GetBlendShapeIndex("Breasts_Big") >= 0 ||
                mesh.GetBlendShapeIndex("Breasts_Cow") >= 0) {
                return true;
            }
            for (var bi = 0; bi < mesh.blendShapeCount; bi++) {
                var nm = mesh.GetBlendShapeName(bi) ?? "";
                if (nm.StartsWith("Shrink_", StringComparison.OrdinalIgnoreCase) ||
                    nm.IndexOf("Breasts_Big", StringComparison.OrdinalIgnoreCase) >= 0 ||
                    nm.IndexOf("Breasts_Cow", StringComparison.OrdinalIgnoreCase) >= 0) {
                    return true;
                }
            }
            return false;
        }

        static bool IsProtectedNonBodyBlendshape(string bsName) => KaihenBlendshape.IsProtectedNonBodyBlendshape(bsName);

        static void SyncCompatibleNativeBodyBlendshapes(
            GameObject root, GameObject outfit, IEnumerable<GameObject> allOutfits,
            OverrideSpec[] overrides, List<string> warnings, List<string> autoAdjustments,
            bool isMochiFitter = false, HashSet<string> preservedBodyShapes = null) {
            if (outfit == null) return;
            var outfitList = (allOutfits ?? new[] { outfit }).Where(o => o != null).ToArray();
            if (outfitList.Length == 0) return;
            bool IsInsideAnyOutfit(Transform tr) => outfitList.Any(o => tr.IsChildOf(o.transform));

            var avatarBodySmrs = root.GetComponentsInChildren<SkinnedMeshRenderer>(true)
                .Where(r => r != null && r.sharedMesh != null && !IsInsideAnyOutfit(r.transform))
                .ToArray();
            if (avatarBodySmrs.Length == 0) return;

            var bodySmr =
                avatarBodySmrs.FirstOrDefault(HasChestOrShrinkBlendshape) ??
                avatarBodySmrs.FirstOrDefault(r =>
                    r.name.IndexOf("body", StringComparison.OrdinalIgnoreCase) >= 0 &&
                    !string.Equals(r.name, "Body", StringComparison.Ordinal)) ??
                avatarBodySmrs.FirstOrDefault(r => string.Equals(r.name, "Body", StringComparison.Ordinal));

            var outfitSmrs = outfit.GetComponentsInChildren<SkinnedMeshRenderer>(true)
                .Where(r => r != null && r.sharedMesh != null)
                .ToArray();
            var outfitShapeNames = outfitSmrs.SelectMany(r => {
                var names = new List<string>();
                for (var bi = 0; bi < r.sharedMesh.blendShapeCount; bi++) {
                    var nm = r.sharedMesh.GetBlendShapeName(bi) ?? "";
                    if (!string.IsNullOrWhiteSpace(nm)) names.Add(nm);
                }
                return names;
            }).ToList();
            var currentBindings = KaihenBlendshape.ReadSyncBindings(root, outfit);
            var shapeChangerNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var syncedLocalShapes = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var allShapeChangerNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var hasOutfitMaControl = false;
            foreach (var other in outfitList) {
                var isCurrent = other == outfit;
                var bindings = KaihenBlendshape.ReadSyncBindings(root, other);
                if (isCurrent) {
                    foreach (var b in bindings) {
                        if (!string.IsNullOrWhiteSpace(b.localShape)) syncedLocalShapes.Add(b.localShape);
                    }
                    if (other.GetComponentsInChildren<MonoBehaviour>(true).Any(mb => mb != null &&
                        (mb.GetType().Name == "ModularAvatarBlendshapeSync" || mb.GetType().Name == "ModularAvatarShapeChanger")))
                        hasOutfitMaControl = true;
                }
                foreach (var nm in KaihenBlendshape.CollectShapeChangerShapeNames(other)) {
                    allShapeChangerNames.Add(nm);
                    if (isCurrent) shapeChangerNames.Add(nm);
                }
            }
            var outfitSupportsBig =
                KaihenBlendshape.OutfitSupportsShape("(Wear bra)Breasts_Big", currentBindings, outfitShapeNames, out _) ||
                KaihenBlendshape.OutfitSupportsShape("(Wear bra)Breasts_Cow", currentBindings, outfitShapeNames, out _);
            var hasOutfitVariants = outfitShapeNames.Any(nm => {
                var norm = NormalizeBlendShapeKey(nm);
                return nm == "(Wear bra)Breasts_Normal" || nm == "(No bra)Breasts_Small" ||
                       nm == "Breasts_Flat" || norm == "breastsnormal" || norm == "breastssmall" || norm == "breastsflat";
            });

            var isMochiTorsoOutfit = isMochiFitter &&
                ComputeVisibleAvatarBounds(root, requireActive: true, r => r.transform.IsChildOf(outfit.transform), out var moBounds) &&
                moBounds.size.y >= 0.25f;

            // 1. Generalized Shrink / Chest / Body Safety Alignment on base avatar body.
            // The default-zero reset is not gated by the outfit's (No bra) sync
            // configuration: an outfit that follows (No bra) keys must not keep
            // Milltina's preset (Wear bra)Breasts_Cow=100 active.
            var resetBySmr = new Dictionary<SkinnedMeshRenderer, List<string>>();
                var resetSmrOrder = new List<SkinnedMeshRenderer>();
                var appliedBySmr = new Dictionary<SkinnedMeshRenderer, List<string>>();
                var appliedSmrOrder = new List<SkinnedMeshRenderer>();
                void ApplyIfUnset(SkinnedMeshRenderer smr, string name, float val, bool above, bool isZeroReset = false) {
                    if (smr == null || smr.sharedMesh == null) return;
                    if (IsExplicitBlendShapeOverride(overrides, smr, root, name)) return;
                    var idx = smr.sharedMesh.GetBlendShapeIndex(name);
                    if (idx < 0) return;
                    var cur = smr.GetBlendShapeWeight(idx);
                    if (above ? cur <= val + 0.01f : cur >= val - 0.01f) return;
                    smr.SetBlendShapeWeight(idx, val);
                    var entry = $"{name}={val:0.#}";
                    if (isZeroReset) {
                        if (!resetBySmr.TryGetValue(smr, out var resetList)) {
                            resetList = new List<string>();
                            resetBySmr[smr] = resetList;
                            resetSmrOrder.Add(smr);
                        }
                        resetList.Add(entry);
                        autoAdjustments?.Add($"body_reset_zero: {smr.name}.{entry}");
                    } else {
                        if (!appliedBySmr.TryGetValue(smr, out var appliedList)) {
                            appliedList = new List<string>();
                            appliedBySmr[smr] = appliedList;
                            appliedSmrOrder.Add(smr);
                        }
                        appliedList.Add(entry);
                        autoAdjustments?.Add($"body_shrink_align: {smr.name}.{entry}");
                        if (preservedBodyShapes != null && Mathf.Abs(val) > 0.01f) {
                            preservedBodyShapes.Add($"{smr.GetInstanceID()}:{name}");
                        }
                    }
                }

                // 1a. Reset avatar body deformation blendshapes to 0 by default when dressing,
                // clearing base-outfit preset weights (squeeze/shrink/chest/thigh/belly/heel) unless
                // explicitly overridden, non-body (face/viseme/appendage), or targeted by MA ShapeChanger.
                // MA BlendshapeSync references follow the reset body value; they are not a user override.
                foreach (var smr in avatarBodySmrs) {
                    if (!HasChestOrShrinkBlendshape(smr)) continue;
                    var bodyMesh = smr.sharedMesh;
                    if (bodyMesh == null) continue;
                    for (var bi = 0; bi < bodyMesh.blendShapeCount; bi++) {
                        var cur = smr.GetBlendShapeWeight(bi);
                        if (Mathf.Abs(cur) <= 0.01f) continue;
                        var bsName = bodyMesh.GetBlendShapeName(bi) ?? "";
                        if (string.IsNullOrWhiteSpace(bsName)) continue;
                        if (IsExplicitBlendShapeOverride(overrides, smr, root, bsName)) continue;
                        if (IsProtectedNonBodyBlendshape(bsName)) continue;
                        if (allShapeChangerNames.Contains(bsName)) continue;
                        if (preservedBodyShapes != null && preservedBodyShapes.Contains($"{smr.GetInstanceID()}:{bsName}")) continue;
                        ApplyIfUnset(smr, bsName, 0f, above: cur > 0f, isZeroReset: true);
                    }
                }

                var hasSpineShrink = HasShapePrefix(shapeChangerNames, "Shrink_Spine");
                var hasChestShrink = HasShapePrefix(shapeChangerNames, "Shrink_Chest");
                var hasUpperArmShrink = HasShapePrefix(shapeChangerNames, "Shrink_Upper_arm");
                var hasHipShrink = HasShapePrefix(shapeChangerNames, "Shrink_Hip");
                var hasUpperLegShrink = HasShapePrefix(shapeChangerNames, "Shrink_Upper_leg");
                var hasWaistShrink = HasShapePrefix(shapeChangerNames, "Shrink_Waist");
                var hasAnyShrink = hasSpineShrink || hasChestShrink || hasUpperArmShrink ||
                    hasHipShrink || hasUpperLegShrink || hasWaistShrink || HasShapePrefix(shapeChangerNames, "Shrink_");

                if (!outfitSupportsBig && (hasOutfitVariants || hasAnyShrink || (isMochiTorsoOutfit && !hasOutfitMaControl))) {
                    foreach (var smr in avatarBodySmrs) {
                        var bodyMesh = smr.sharedMesh;
                        if (bodyMesh == null) continue;
                        for (var bi = 0; bi < bodyMesh.blendShapeCount; bi++) {
                            var bsName = bodyMesh.GetBlendShapeName(bi) ?? "";
                            if (bsName.IndexOf("Breasts_Big", StringComparison.OrdinalIgnoreCase) >= 0 ||
                                bsName.IndexOf("Breasts_Cow", StringComparison.OrdinalIgnoreCase) >= 0 ||
                                bsName.IndexOf("Nipple_ON", StringComparison.OrdinalIgnoreCase) >= 0) {
                                ApplyIfUnset(smr, bsName, 0f, true);
                            }
                        }
                    }
                }
                if (hasAnyShrink && bodySmr != null && bodySmr.sharedMesh != null) {
                    if (hasUpperArmShrink && !HasShapePrefix(shapeChangerNames, "Shrink_Shoulder") && !hasChestShrink)
                        ApplyIfUnset(bodySmr, "Shrink_Shoulder", 25f, false);
                    if (hasHipShrink && !hasUpperLegShrink && !shapeChangerNames.Contains("Thigh_small")) {
                        if (bodySmr.sharedMesh.GetBlendShapeIndex("Thigh_small") >= 0)
                            ApplyIfUnset(bodySmr, "Thigh_small", 100f, false);
                        else if (bodySmr.sharedMesh.GetBlendShapeIndex("Shrink_Upper_leg_1") >= 0)
                            ApplyIfUnset(bodySmr, "Shrink_Upper_leg_1", 30f, false);
                        else
                            ApplyIfUnset(bodySmr, "Shrink_Upper_leg", 30f, false);
                    }
                    if (hasSpineShrink && hasHipShrink && !hasWaistShrink)
                        ApplyIfUnset(bodySmr, "Shrink_Waist", 50f, false);
                    if (hasUpperLegShrink && hasSpineShrink && !hasHipShrink)
                        ApplyIfUnset(bodySmr, "Shrink_Hip", 30f, false);
                }
                foreach (var smr in resetSmrOrder) {
                    var resetBody = resetBySmr[smr];
                    if (resetBody.Count > 0) {
                        EditorUtility.SetDirty(smr);
                        warnings.Add($"Auto-reset '{smr.name}' blendshapes to 0: " + string.Join(", ", resetBody));
                    }
                }
                foreach (var smr in appliedSmrOrder) {
                    var appliedBody = appliedBySmr[smr];
                    if (appliedBody.Count > 0) {
                        EditorUtility.SetDirty(smr);
                        warnings.Add($"Auto-aligned '{smr.name}' blendshapes: " + string.Join(", ", appliedBody));
                    }
                }

            if (isMochiFitter) return;

            // 2. Cross-Mesh Avatar -> Outfit Active BlendShape Mirroring (weight > 0.5f -> currently ~0f).
            var activeExact = new Dictionary<string, float>(StringComparer.Ordinal);
            var activeCanon = new Dictionary<string, float>(StringComparer.Ordinal);
            var activeNorm = new Dictionary<string, float>(StringComparer.Ordinal);
            foreach (var avSmr in avatarBodySmrs) {
                if (!avSmr.gameObject.activeInHierarchy) continue;
                var mesh = avSmr.sharedMesh;
                for (var bi = 0; bi < mesh.blendShapeCount; bi++) {
                    var weight = avSmr.GetBlendShapeWeight(bi);
                    if (weight <= 0.5f) continue;
                    var bname = mesh.GetBlendShapeName(bi) ?? "";
                    if (string.IsNullOrWhiteSpace(bname) ||
                        bname.StartsWith("Shrink_", StringComparison.OrdinalIgnoreCase) ||
                        bname.StartsWith("vrc.", StringComparison.OrdinalIgnoreCase)) {
                        continue;
                    }
                    if (!activeExact.TryGetValue(bname, out var prevExact) || weight > prevExact) {
                        activeExact[bname] = weight;
                    }
                    var canon = KaihenBlendshape.CanonicalBlendShapeKey(bname);
                    if (canon.Length >= 3 && (!activeCanon.TryGetValue(canon, out var prevCanon) || weight > prevCanon)) {
                        activeCanon[canon] = weight;
                    }
                    var norm = NormalizeBlendShapeKey(bname);
                    if (norm.Length >= 3 && (!activeNorm.TryGetValue(norm, out var prevNorm) || weight > prevNorm)) {
                        activeNorm[norm] = weight;
                    }
                }
            }
            if (activeExact.Count == 0 && activeCanon.Count == 0 && activeNorm.Count == 0) return;

            var mirroredSummary = new List<string>();
            foreach (var outSmr in outfitSmrs) {
                var mesh = outSmr.sharedMesh;
                var smrDirty = false;
                for (var bi = 0; bi < mesh.blendShapeCount; bi++) {
                    if (outSmr.GetBlendShapeWeight(bi) > 0.5f) continue;
                    var outName = mesh.GetBlendShapeName(bi) ?? "";
                    if (string.IsNullOrWhiteSpace(outName) ||
                        outName.StartsWith("Shrink_", StringComparison.OrdinalIgnoreCase) ||
                        outName.StartsWith("vrc.", StringComparison.OrdinalIgnoreCase)) {
                        continue;
                    }
                    if (syncedLocalShapes.Contains(outName)) continue;
                    if (IsExplicitBlendShapeOverride(overrides, outSmr, root, outName)) continue;
                    var matched = false;
                    var targetWeight = 0f;
                    if (activeExact.TryGetValue(outName, out var exactVal)) {
                        matched = true;
                        targetWeight = exactVal;
                    } else {
                        var outCanon = KaihenBlendshape.CanonicalBlendShapeKey(outName);
                        if (outCanon.Length >= 3 && activeCanon.TryGetValue(outCanon, out var canonVal)) {
                            matched = true;
                            targetWeight = canonVal;
                        } else if (KaihenBlendshape.BraMode(outName).Length == 0) {
                            // Unprefixed legacy outfit shape may follow a prefixed body shape
                            // only when it is not explicitly bound to a specific bra mode.
                            var norm = NormalizeBlendShapeKey(outName);
                            if (norm.Length >= 3 && activeNorm.TryGetValue(norm, out var normVal)) {
                                matched = true;
                                targetWeight = normVal;
                            }
                        }
                    }
                    if (!matched || targetWeight <= 0.5f) continue;
                    outSmr.SetBlendShapeWeight(bi, targetWeight);
                    smrDirty = true;
                    var itemStr = $"{outSmr.name}.{outName}={targetWeight:0.#}";
                    mirroredSummary.Add(itemStr);
                    autoAdjustments?.Add($"blendshape_mirror: {itemStr}");
                }
                if (smrDirty) EditorUtility.SetDirty(outSmr);
            }
            if (mirroredSummary.Count > 0) {
                warnings.Add("Auto-mirrored avatar->outfit blendshapes: " + string.Join(", ", mirroredSummary));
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
            var matFolder = MaterialDirectory + "/" + OutputName(job);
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
            var hasAnyMochi = attachedItems.Where((it, idx) =>
                it != null && string.Equals(FitSpecForItem(job, idx).fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase)).Any();
            if (hasAnyMochi) {
                var baseBones = new Dictionary<string, Transform>(StringComparer.OrdinalIgnoreCase);
                foreach (var tr in root.GetComponentsInChildren<Transform>(true)) {
                    if (tr == null || attachedItems.Any(it => it != null && tr.IsChildOf(it.transform))) continue;
                    var n = Regex.Replace(tr.name ?? "", @"[\s._-]+", "").ToLowerInvariant();
                    if (!string.IsNullOrEmpty(n) && !baseBones.ContainsKey(n)) baseBones[n] = tr;
                }
                for (var idx = 0; idx < attachedItems.Length; idx++) {
                    var it = attachedItems[idx];
                    if (it == null) continue;
                    if (!string.Equals(FitSpecForItem(job, idx).fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase)) continue;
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

        static int? TryReadIntMember(object obj, string name) {
            if (obj == null) return null;
            const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance;
            object val = null;
            var t = obj.GetType();
            var f = t.GetField(name, flags);
            if (f != null) val = f.GetValue(obj);
            else {
                var p = t.GetProperty(name, flags);
                if (p != null) val = p.GetValue(obj);
            }
            if (val == null) return null;
            if (val is int iv) return iv;
            try { return Convert.ToInt32(val); } catch { return null; }
        }

        static object TryReadObjectMember(object obj, string name) {
            if (obj == null) return null;
            const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance;
            var t = obj.GetType();
            var f = t.GetField(name, flags);
            if (f != null) return f.GetValue(obj);
            var p = t.GetProperty(name, flags);
            return p != null ? p.GetValue(obj) : null;
        }

        static string RunHeadlessSdkDiagnostics(GameObject target, List<string> warnings, List<string> errors) {
            var isMobile = EditorUserBuildSettings.activeBuildTarget == BuildTarget.Android ||
                           EditorUserBuildSettings.activeBuildTarget == BuildTarget.iOS;
            int? physicsColliderCount = null;
            int? physBoneTransformCount = null;
            int? physBoneComponentCount = null;
            int? physBoneColliderCount = null;
            string overallRating = null;

            try {
                // Refresh VRC constraints first if available so AvatarPerformance stats stay accurate.
                var constraintBaseType = FindTypeInLoadedAssemblies("VRC.Dynamics.VRCConstraintBase");
                var constraintMgrType = FindTypeInLoadedAssemblies("VRC.Dynamics.VRCConstraintManager");
                if (constraintBaseType != null && constraintMgrType != null) {
                    var refreshMethod = constraintMgrType.GetMethod(
                        "Sdk_ManuallyRefreshGroups", BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static);
                    if (refreshMethod != null) {
                        var found = target.GetComponentsInChildren(constraintBaseType, true);
                        var typedArray = Array.CreateInstance(constraintBaseType, found.Length);
                        Array.Copy(found, typedArray, found.Length);
                        refreshMethod.Invoke(null, new object[] { typedArray });
                    }
                }
            } catch {
                // Non-fatal if constraint refresh API differs across SDK versions.
            }

            try {
                var perfType = FindTypeInLoadedAssemblies("VRC.SDKBase.Validation.Performance.AvatarPerformance");
                var statsType = FindTypeInLoadedAssemblies("VRC.SDKBase.Validation.Performance.Stats.AvatarPerformanceStats");
                if (perfType != null && statsType != null) {
                    object stats = null;
                    var boolCtor = statsType.GetConstructor(new[] { typeof(bool) });
                    if (boolCtor != null) stats = boolCtor.Invoke(new object[] { isMobile });
                    else stats = Activator.CreateInstance(statsType);

                    var calc4 = perfType.GetMethod(
                        "CalculatePerformanceStats",
                        BindingFlags.Public | BindingFlags.Static,
                        null,
                        new[] { typeof(string), typeof(GameObject), statsType, typeof(bool) },
                        null);
                    if (calc4 != null) {
                        calc4.Invoke(null, new object[] { target.name, target, stats, isMobile });
                    } else {
                        var calc3 = perfType.GetMethod(
                            "CalculatePerformanceStats",
                            BindingFlags.Public | BindingFlags.Static,
                            null,
                            new[] { typeof(string), typeof(GameObject), statsType },
                            null);
                        calc3?.Invoke(null, new object[] { target.name, target, stats });
                    }

                    physicsColliderCount = TryReadIntMember(stats, "physicsColliderCount");
                    var physBoneObj = TryReadObjectMember(stats, "physBone");
                    if (physBoneObj != null) {
                        physBoneComponentCount = TryReadIntMember(physBoneObj, "componentCount");
                        physBoneTransformCount = TryReadIntMember(physBoneObj, "transformCount");
                        physBoneColliderCount = TryReadIntMember(physBoneObj, "colliderCount");
                    }

                    var catType = FindTypeInLoadedAssemblies("VRC.SDKBase.Validation.Performance.AvatarPerformanceCategory");
                    var getRating = statsType.GetMethod("GetPerformanceRatingForCategory", BindingFlags.Public | BindingFlags.Instance);
                    if (catType != null && getRating != null) {
                        var overallEnum = Enum.Parse(catType, "Overall");
                        overallRating = getRating.Invoke(stats, new[] { overallEnum })?.ToString();
                    }
                }
            } catch (Exception ex) {
                warnings.Add("Headless AvatarPerformance reflection fallback: " + ex.GetType().Name);
            }

            // Fallback direct component counts if AvatarPerformance did not populate a metric.
            if (!physicsColliderCount.HasValue) {
                physicsColliderCount = target.GetComponentsInChildren<Collider>(false)
                    .Count(c => c != null && c.enabled && !c.gameObject.CompareTag("EditorOnly"));
            }
            if (!physBoneComponentCount.HasValue || !physBoneTransformCount.HasValue || !physBoneColliderCount.HasValue) {
                var allActiveComps = target.GetComponentsInChildren<Component>(false)
                    .Where(c => c != null && !c.gameObject.CompareTag("EditorOnly"))
                    .ToArray();
                var pbComps = allActiveComps
                    .Where(c => c.GetType().Name == "VRCPhysBone" && (!(c is Behaviour b) || b.enabled))
                    .ToArray();
                if (!physBoneComponentCount.HasValue) physBoneComponentCount = pbComps.Length;
                if (!physBoneTransformCount.HasValue) {
                    var seenBones = new HashSet<Transform>();
                    foreach (var pb in pbComps) {
                        var rootTr = TryReadObjectMember(pb, "rootTransform") as Transform ?? pb.transform;
                        if (rootTr == null) continue;
                        foreach (var tr in rootTr.GetComponentsInChildren<Transform>(false)) {
                            if (tr != null && !tr.gameObject.CompareTag("EditorOnly")) seenBones.Add(tr);
                        }
                    }
                    physBoneTransformCount = seenBones.Count;
                }
                if (!physBoneColliderCount.HasValue) {
                    physBoneColliderCount = allActiveComps.Count(c =>
                        c.GetType().Name == "VRCPhysBoneCollider" && (!(c is Behaviour b) || b.enabled));
                }
            }

            if (physicsColliderCount.Value > 8) {
                warnings.Add(
                    $"VRChat SDK check: Physics Collider Count is {physicsColliderCount.Value} (> Maximum 8). " +
                    "Excess Unity Collider components degrade or block VRChat SDK performance validation.");
            }
            if (physBoneColliderCount.Value > 16) {
                warnings.Add(
                    $"VRChat SDK check: Phys Bone Collider Count is {physBoneColliderCount.Value} " +
                    (physBoneColliderCount.Value > 256 ? "(exceeds hard VRChat SDK limit 256)." : "(exceeds Poor threshold 16)."));
            }
            if (physBoneTransformCount.Value > 128) {
                warnings.Add(
                    $"VRChat SDK check: Phys Bone Transform Count is {physBoneTransformCount.Value} (> 128 VeryPoor threshold). " +
                    "Consider reducing PhysBone chains or letting Avatar Optimizer merge unused bones.");
            }
            if (physBoneComponentCount.Value > 256) {
                warnings.Add(
                    $"VRChat SDK check: Phys Bone Component Count is {physBoneComponentCount.Value} (exceeds hard VRChat SDK limit 256).");
            }

            // Humanoid Animator & foot-floor diagnostics (mirrors VRCSdkControlPanelAvatarBuilder.OnGUIAvatarCheck).
            var anim = target.GetComponent<Animator>();
            if (anim == null) {
                warnings.Add("VRChat SDK check: Avatar does not contain an Animator component and will not animate in VRChat.");
            } else if (!anim.isHuman) {
                warnings.Add("VRChat SDK check: Avatar Animator is not configured as a Humanoid rig.");
            } else {
                var lFoot = anim.GetBoneTransform(HumanBodyBones.LeftFoot);
                var rFoot = anim.GetBoneTransform(HumanBodyBones.RightFoot);
                if (lFoot == null || rFoot == null) {
                    warnings.Add("VRChat SDK check: Humanoid avatar is missing LeftFoot or RightFoot bone mapping.");
                } else {
                    var lFootPos = lFoot.position - target.transform.position;
                    var rFootPos = rFoot.position - target.transform.position;
                    var minFootY = Mathf.Min(lFootPos.y, rFootPos.y);
                    if (minFootY < 0f) {
                        warnings.Add(
                            $"VRChat SDK check: Avatar feet are beneath the avatar's origin (minFootY={minFootY:F3}m < 0). " +
                            "足元高さ調整 (floor_adjust_offset) の設定または足ボーン位置を確認してください。");
                    }
                }
            }

            // LipSync / VisemeSkinnedMesh diagnostics (mirrors VRCSdkControlPanelAvatarBuilder.OnGUIAvatarCheck).
            var avatarDesc = Components(target, DescriptorType).FirstOrDefault();
            if (avatarDesc != null) {
                var lipSyncVal = TryReadObjectMember(avatarDesc, "lipSync")?.ToString();
                var visemeMesh = TryReadObjectMember(avatarDesc, "VisemeSkinnedMesh") as UnityEngine.Object;
                if (string.Equals(lipSyncVal, "VisemeBlendShape", StringComparison.Ordinal) && visemeMesh == null) {
                    warnings.Add("VRChat SDK check: LipSync is set to VisemeBlendShape, but VisemeSkinnedMesh (Face Mesh) is not specified.");
                }
            }

            return $"overall={overallRating ?? "unknown"}, physicsColliders={physicsColliderCount.Value}, physBoneTransforms={physBoneTransformCount.Value}, physBoneColliders={physBoneColliderCount.Value}";
        }

        static bool TryRunSdkValidationAndAutoFix(GameObject target, List<string> warnings, List<string> errors) {
            var applied = false;
            try {
                var panelType = FindTypeInLoadedAssemblies("VRCSdkControlPanel");
                var builderType = FindTypeInLoadedAssemblies("VRCSdkControlPanelAvatarBuilder");
                if (panelType == null || builderType == null) {
                    var headlessSummary = RunHeadlessSdkDiagnostics(target, warnings, errors);
                    warnings.Add($"Headless VRChat SDK diagnostics ran ({headlessSummary}); VRCSdkControlPanel unavailable for GUI-only AutoFix.");
                    return false;
                }
                var panelWindow = panelType.GetField("window", BindingFlags.Public | BindingFlags.Static)?.GetValue(null) as UnityEngine.Object;
                if (panelWindow == null) {
                    var headlessSummary = RunHeadlessSdkDiagnostics(target, warnings, errors);
                    warnings.Add($"Headless VRChat SDK diagnostics ran in batchmode ({headlessSummary}); GUI-only texture AutoFix remains deferred to Editor review if needed.");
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
                    var headlessSummary = RunHeadlessSdkDiagnostics(target, warnings, errors);
                    warnings.Add($"Headless VRChat SDK diagnostics ran ({headlessSummary}); SDK AvatarBuilder not logged in or active, so GUI-only texture AutoFix remains deferred.");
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

        static string BytesSha256(byte[] bytes) {
            using (var sha = System.Security.Cryptography.SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant();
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

        struct RenderPixelMetrics {
            public bool ok;
            public float foreground_ratio;
            public float magenta_ratio;
            public float border_clip_ratio;
            public byte[] signature;
        }

        struct PreviewQaMetrics {
            public bool has_data;
            public float min_foreground_ratio;
            public float max_magenta_ratio;
            public float max_border_clip_ratio;
            public float modbase_diff_ratio;
        }

        static bool IsFiniteVector(Vector3 v) =>
            !float.IsNaN(v.x) && !float.IsNaN(v.y) && !float.IsNaN(v.z) &&
            !float.IsInfinity(v.x) && !float.IsInfinity(v.y) && !float.IsInfinity(v.z);

        static bool IsActiveInHierarchy(Transform tr, Transform root) {
            for (var cur = tr; cur != null; cur = cur.parent) {
                if (!cur.gameObject.activeSelf) return false;
                if (cur == root) return true;
            }
            return tr != null && tr.gameObject.activeInHierarchy;
        }

        static bool IsRenderableMesh(Renderer r, bool requireActive) {
            if (r == null) return false;
            if (requireActive && (!r.gameObject.activeInHierarchy || !r.enabled)) return false;
            if (r is ParticleSystemRenderer || r is TrailRenderer || r is LineRenderer) return false;
            if (IsHelperRenderer(r)) return false;
            if (r is SkinnedMeshRenderer smr) return smr.sharedMesh != null;
            if (r is MeshRenderer) return r.GetComponent<MeshFilter>()?.sharedMesh != null;
            return false;
        }

        static bool TryGetRendererWorldBounds(Renderer r, out Bounds b) {
            b = default;
            if (r == null) return false;
            if (r is SkinnedMeshRenderer smr && smr.sharedMesh != null && smr.sharedMesh.vertexCount > 0) {
                var baked = new Mesh();
                try {
                    smr.BakeMesh(baked, false);
                    var verts = baked.vertices;
                    if (verts != null && verts.Length > 0) {
                        // BakeMesh(..., false) ignores smr.transform.lossyScale (important for 0.01-scaled FBX meshes).
                        var l2w = Matrix4x4.TRS(smr.transform.position, smr.transform.rotation, Vector3.one);
                        var first = l2w.MultiplyPoint3x4(verts[0]);
                        var min = first;
                        var max = first;
                        for (var i = 1; i < verts.Length; i++) {
                            var p = l2w.MultiplyPoint3x4(verts[i]);
                            if (p.x < min.x) min.x = p.x;
                            if (p.y < min.y) min.y = p.y;
                            if (p.z < min.z) min.z = p.z;
                            if (p.x > max.x) max.x = p.x;
                            if (p.y > max.y) max.y = p.y;
                            if (p.z > max.z) max.z = p.z;
                        }
                        if (IsFiniteVector(min) && IsFiniteVector(max)) {
                            b = new Bounds((min + max) * 0.5f, max - min);
                            if (b.size.sqrMagnitude > 1e-6f) return true;
                        }
                    }
                } catch {
                    // Fall back to Renderer.bounds when BakeMesh fails in batchmode.
                } finally {
                    UnityEngine.Object.DestroyImmediate(baked);
                }
            }
            var rb = r.bounds;
            if (IsFiniteVector(rb.center) && IsFiniteVector(rb.extents) && rb.size.sqrMagnitude > 1e-6f) {
                b = rb;
                return true;
            }
            if (r is SkinnedMeshRenderer smrFallback && smrFallback.sharedMesh != null) {
                var lb = smrFallback.localBounds;
                if (lb.size.sqrMagnitude <= 1e-6f) lb = smrFallback.sharedMesh.bounds;
                if (IsFiniteVector(lb.center) && IsFiniteVector(lb.extents) && lb.size.sqrMagnitude > 1e-6f) {
                    b = new Bounds(r.transform.TransformPoint(lb.center),
                        Vector3.Scale(lb.size, new Vector3(
                            Mathf.Abs(r.transform.lossyScale.x),
                            Mathf.Abs(r.transform.lossyScale.y),
                            Mathf.Abs(r.transform.lossyScale.z))));
                    return b.size.sqrMagnitude > 1e-6f;
                }
            }
            return false;
        }

        static bool ComputeVisibleAvatarBounds(
            GameObject root, bool requireActive, Func<Renderer, bool> predicate, out Bounds bounds) {
            bounds = new Bounds(root != null ? root.transform.position : Vector3.zero, Vector3.zero);
            if (root == null) return false;
            var hasBounds = false;
            foreach (var r in root.GetComponentsInChildren<Renderer>(true)) {
                if (!IsRenderableMesh(r, requireActive)) continue;
                var scale = r.transform.lossyScale;
                if (KaihenVisualQa.IsEffectivelyZeroScale(scale.x, scale.y, scale.z)) continue;
                if (predicate != null && !predicate(r)) continue;
                if (!TryGetRendererWorldBounds(r, out var rb)) continue;
                if (!hasBounds) { bounds = rb; hasBounds = true; } else bounds.Encapsulate(rb);
            }
            return hasBounds;
        }

        static RenderPixelMetrics AnalyzeRenderTexture(Texture2D tex, int sigSize = 64) {
            var metrics = new RenderPixelMetrics();
            if (tex == null || tex.width <= 0 || tex.height <= 0) return metrics;
            var pixels = tex.GetPixels32();
            var w = tex.width;
            var h = tex.height;
            if (pixels == null || pixels.Length != w * h) return metrics;
            var bg = pixels[0];
            var fg = 0;
            var magenta = 0;
            var borderTotal = 0;
            var borderFg = 0;
            for (var y = 0; y < h; y++) {
                var isBorderY = y < 2 || y >= h - 2;
                var row = y * w;
                for (var x = 0; x < w; x++) {
                    var p = pixels[row + x];
                    var isFg = p.a > 8 && (Math.Abs(p.r - bg.r) > 8 || Math.Abs(p.g - bg.g) > 8 || Math.Abs(p.b - bg.b) > 8);
                    var isBorder = isBorderY || x < 2 || x >= w - 2;
                    if (isBorder) borderTotal++;
                    if (!isFg) continue;
                    fg++;
                    if (isBorder) borderFg++;
                    if (p.r >= 210 && p.g <= 45 && p.b >= 210) magenta++;
                }
            }
            metrics.ok = fg > Math.Max(8, (w * h) / 2000);
            metrics.foreground_ratio = fg / (float)(w * h);
            metrics.magenta_ratio = fg > 0 ? magenta / (float)fg : 0f;
            metrics.border_clip_ratio = borderTotal > 0 ? borderFg / (float)borderTotal : 0f;
            if (sigSize > 0) {
                var sig = new byte[sigSize * sigSize * 4];
                for (var sy = 0; sy < sigSize; sy++) {
                    var y = (int)(((sy + 0.5f) / sigSize) * h);
                    if (y >= h) y = h - 1;
                    for (var sx = 0; sx < sigSize; sx++) {
                        var x = (int)(((sx + 0.5f) / sigSize) * w);
                        if (x >= w) x = w - 1;
                        var p = pixels[y * w + x];
                        var isFg = p.a > 8 && (Math.Abs(p.r - bg.r) > 8 || Math.Abs(p.g - bg.g) > 8 || Math.Abs(p.b - bg.b) > 8);
                        var o = (sy * sigSize + sx) * 4;
                        sig[o] = p.r;
                        sig[o + 1] = p.g;
                        sig[o + 2] = p.b;
                        sig[o + 3] = isFg ? (byte)255 : (byte)0;
                    }
                }
                metrics.signature = sig;
            }
            return metrics;
        }

        static float CompareSignatureDiff(byte[] a, byte[] b) {
            if (a == null || b == null || a.Length != b.Length || a.Length == 0) return -1f;
            var unionFg = 0;
            var diffPx = 0;
            for (var i = 0; i < a.Length; i += 4) {
                var fa = a[i + 3] > 0;
                var fb = b[i + 3] > 0;
                if (!fa && !fb) continue;
                unionFg++;
                if (fa != fb ||
                    Math.Abs(a[i] - b[i]) + Math.Abs(a[i + 1] - b[i + 1]) + Math.Abs(a[i + 2] - b[i + 2]) > 42) {
                    diffPx++;
                }
            }
            return unionFg > 0 ? diffPx / (float)unionFg : 0f;
        }

        static bool RenderUtilitySnapshot(
            GameObject prefab, string outPath, int size, Vector3 viewDir, float distanceScale,
            bool focusLowerFeet, bool strictActiveOnly = true, string[] hidePaths = null,
            Bounds? overrideBounds = null, Action<RenderPixelMetrics> onMetrics = null,
            Action<Bounds> onBounds = null) {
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
                if (hidePaths != null) {
                    foreach (var hp in hidePaths) {
                        if (string.IsNullOrEmpty(hp)) continue;
                        var tr = clone.transform.Find(hp);
                        if (tr != null) tr.gameObject.SetActive(false);
                    }
                }
                foreach (var smr in clone.GetComponentsInChildren<SkinnedMeshRenderer>(false)) {
                    if (smr != null) smr.updateWhenOffscreen = true;
                }
                Bounds bounds;
                if (overrideBounds.HasValue) {
                    bounds = overrideBounds.Value;
                } else if (!ComputeVisibleAvatarBounds(clone, requireActive: strictActiveOnly, predicate: null, out bounds) &&
                           !(!strictActiveOnly || ComputeVisibleAvatarBounds(clone, requireActive: false, predicate: null, out bounds))) {
                    bounds = new Bounds(clone.transform.position, Vector3.one * 0.5f);
                }
                onBounds?.Invoke(bounds);
                var tanHalfFov = Mathf.Tan(util.cameraFieldOfView * 0.5f * Mathf.Deg2Rad);
                var vdirNorm = viewDir.normalized;
                var right = Vector3.Cross(Vector3.up, vdirNorm);
                if (right.sqrMagnitude < 1e-5f) right = Vector3.right;
                right.Normalize();
                var focusPoint = bounds.center;
                float dist;
                if (focusLowerFeet) {
                    var footH = Math.Min(bounds.size.y * 0.20f, 0.30f);
                    focusPoint = new Vector3(bounds.center.x, bounds.min.y + footH * 0.5f, bounds.center.z);
                    var reqHalf = Math.Max(Math.Max(bounds.extents.x, bounds.extents.z), Math.Max(footH * 0.55f, 0.14f));
                    dist = (reqHalf / Math.Max(tanHalfFov, 0.05f)) * distanceScale;
                } else {
                    dist = KaihenVisualQa.ComputePreviewCameraDistance(
                        bounds.extents.x, bounds.extents.y, bounds.extents.z,
                        vdirNorm.x, vdirNorm.y, vdirNorm.z,
                        util.cameraFieldOfView, aspect: 1.0f, distanceScale: distanceScale);
                }
                util.camera.transform.position = focusPoint + vdirNorm * dist;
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
                    var metrics = AnalyzeRenderTexture(readable);
                    onMetrics?.Invoke(metrics);
                    if (!string.IsNullOrEmpty(outPath)) {
                        Directory.CreateDirectory(Path.GetDirectoryName(outPath));
                        File.WriteAllBytes(outPath + ".tmp", readable.EncodeToPNG());
                        if (File.Exists(outPath)) File.Delete(outPath);
                        File.Move(outPath + ".tmp", outPath);
                    }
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
            RenderUtilitySnapshot(
                prefab, outPath, 256, new Vector3(0.32f, 0.22f, 1.0f), 1.14f,
                focusLowerFeet: false, strictActiveOnly: false);

        static void RenderMultiAnglePreviews(
            GameObject prefab, string selectionId, string projectRoot, string[] attachedRelativePaths,
            out string[] relPaths, out string status, out string reason, out PreviewQaMetrics qaMetrics) {
            qaMetrics = new PreviewQaMetrics {
                has_data = false,
                min_foreground_ratio = 0f,
                max_magenta_ratio = 0f,
                max_border_clip_ratio = 0f,
                modbase_diff_ratio = -1f,
            };
            if (SystemInfo.graphicsDeviceType == UnityEngine.Rendering.GraphicsDeviceType.Null) {
                relPaths = Array.Empty<string>();
                status = "skipped";
                reason = "ヘッドレス環境（GPU無効）のためUnityプレビュー画像を生成しませんでした";
                return;
            }
            var angles = new[] {
                ("front.png", new Vector3(0.0f, 0.06f, 1.0f), 1.10f, false),
                ("diagonal.png", new Vector3(0.55f, 0.12f, 0.85f), 1.10f, false),
                ("back.png", new Vector3(0.0f, 0.08f, -1.0f), 1.10f, false),
                ("feet.png", new Vector3(0.42f, 0.16f, 0.92f), 1.18f, true),
            };
            var rendered = new List<string>(angles.Length);
            var sigByFile = new Dictionary<string, byte[]>(StringComparer.Ordinal);
            var minFg = 1f;
            var maxMag = 0f;
            var maxBorder = 0f;
            Bounds? sharedBounds = null;
            var previewDirRel = ".kaihenfactory/previews/" + selectionId;
            foreach (var (fileName, dir, distScale, feet) in angles) {
                var rel = previewDirRel + "/" + fileName;
                var abs = Path.Combine(projectRoot, rel);
                RenderPixelMetrics capturedMetrics = default;
                var hasMetrics = false;
                if (RenderUtilitySnapshot(
                    prefab, abs, 512, dir, distScale, feet, strictActiveOnly: true,
                    hidePaths: null, overrideBounds: null,
                    onMetrics: m => { capturedMetrics = m; hasMetrics = true; },
                    onBounds: b => { if (!sharedBounds.HasValue) sharedBounds = b; })) {
                    rendered.Add(rel);
                    if (hasMetrics) {
                        qaMetrics.has_data = true;
                        if (capturedMetrics.foreground_ratio < minFg) minFg = capturedMetrics.foreground_ratio;
                        if (capturedMetrics.magenta_ratio > maxMag) maxMag = capturedMetrics.magenta_ratio;
                        if (!feet && capturedMetrics.border_clip_ratio > maxBorder) maxBorder = capturedMetrics.border_clip_ratio;
                        if (capturedMetrics.signature != null) sigByFile[fileName] = capturedMetrics.signature;
                    }
                }
            }
            if (qaMetrics.has_data) {
                qaMetrics.min_foreground_ratio = minFg;
                qaMetrics.max_magenta_ratio = maxMag;
                qaMetrics.max_border_clip_ratio = maxBorder;
            }
            if (attachedRelativePaths != null && attachedRelativePaths.Length > 0 && sharedBounds.HasValue) {
                var diffs = new List<float>();
                foreach (var (fileName, dir, distScale, _) in angles.Take(2)) {
                    if (!sigByFile.TryGetValue(fileName, out var variantSig)) continue;
                    RenderPixelMetrics baseMetrics = default;
                    if (RenderUtilitySnapshot(
                        prefab, null, 256, dir, distScale, focusLowerFeet: false, strictActiveOnly: true,
                        hidePaths: attachedRelativePaths, overrideBounds: sharedBounds,
                        onMetrics: m => baseMetrics = m) && baseMetrics.signature != null) {
                        var diff = CompareSignatureDiff(baseMetrics.signature, variantSig);
                        if (diff >= 0f) diffs.Add(diff);
                    }
                }
                if (diffs.Count > 0) qaMetrics.modbase_diff_ratio = diffs.Average();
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

        static void CollectFaceEmoModes(SerializableMenuItemListBase list, List<FaceEmoModeEntry> output) {
            if (list == null) return;
            var types = list.Types ?? new List<MenuItemType>();
            var ids = list.Ids ?? new List<string>();
            var modes = list.Modes ?? new List<SerializableMode>();
            var groups = list.Groups ?? new List<SerializableGroup>();
            if (types.Count == 0) {
                for (var i = 0; i < modes.Count; i++) {
                    if (modes[i] == null) continue;
                    output.Add(new FaceEmoModeEntry {
                        id = i < ids.Count && !string.IsNullOrWhiteSpace(ids[i]) ? ids[i] : modes[i].name,
                        mode = modes[i],
                    });
                }
                return;
            }
            var modeIndex = 0;
            var groupIndex = 0;
            for (var i = 0; i < types.Count; i++) {
                if (types[i] == MenuItemType.Mode) {
                    if (modeIndex < modes.Count && modes[modeIndex] != null) {
                        output.Add(new FaceEmoModeEntry {
                            id = i < ids.Count && !string.IsNullOrWhiteSpace(ids[i]) ? ids[i] : modes[modeIndex].name,
                            mode = modes[modeIndex],
                        });
                    }
                    modeIndex++;
                } else if (types[i] == MenuItemType.Group) {
                    if (groupIndex < groups.Count) CollectFaceEmoModes(groups[groupIndex], output);
                    groupIndex++;
                }
            }
        }

        static AnimationClip ResolveFaceEmoExpressionClip(SerializableAnimation animation, out string reason) {
            reason = "";
            var guid = (animation != null ? animation.GUID : "") ?? "";
            guid = guid.Trim();
            if (string.IsNullOrEmpty(guid)) {
                reason = "表情アニメーションが未設定です";
                return null;
            }
            var assetPath = AssetDatabase.GUIDToAssetPath(guid);
            if (string.IsNullOrWhiteSpace(assetPath)) {
                reason = "表情アニメーションの参照先が見つかりません";
                return null;
            }
            var clip = AssetDatabase.LoadAssetAtPath<AnimationClip>(assetPath);
            if (clip == null) {
                reason = "表情アニメーションクリップを読み込めません: " + Path.GetFileName(assetPath);
                return null;
            }
            return clip;
        }

        static bool TryExtractFaceEmoClipBindings(
            AnimationClip clip, out List<ExpressionBinding> bindings, out string reason) {
            bindings = new List<ExpressionBinding>();
            reason = "";
            if (clip == null) {
                reason = "表情アニメーションクリップがありません";
                return false;
            }
            if (AnimationUtility.GetObjectReferenceCurveBindings(clip).Length > 0) {
                reason = "未対応のオブジェクト参照カーブを含みます";
                return false;
            }
            var curveBindings = AnimationUtility.GetCurveBindings(clip);
            if (curveBindings == null || curveBindings.Length == 0) {
                reason = "表情アニメーションに切り替えカーブがありません";
                return false;
            }
            foreach (var curveBinding in curveBindings) {
                var curve = AnimationUtility.GetEditorCurve(clip, curveBinding);
                if (curve == null || curve.keys == null || curve.keys.Length == 0) {
                    reason = "空のアニメーションカーブがあります: " + (curveBinding.propertyName ?? "");
                    return false;
                }
                var firstValue = curve.keys[0].value;
                var lastValue = curve.keys[curve.keys.Length - 1].value;
                var typeName = curveBinding.type == typeof(SkinnedMeshRenderer) ? "SkinnedMeshRenderer"
                    : curveBinding.type == typeof(GameObject) ? "GameObject"
                    : (curveBinding.type != null ? curveBinding.type.FullName : "");
                if (!KaihenExpressionPreset.TryCreateBindingFromCurve(
                    typeName, curveBinding.propertyName, curveBinding.path,
                    curve.keys.Length, firstValue, lastValue, out var binding, out var bindingReason)) {
                    reason = bindingReason;
                    return false;
                }
                bindings.Add(binding);
            }
            if (bindings.Count == 0) {
                reason = "利用できる表情カーブがありません";
                return false;
            }
            return true;
        }

        static ExpressionAvailability BuildExpressionAvailability(GameObject prefab) {
            var availability = new ExpressionAvailability();
            if (prefab == null) return availability;
            foreach (var smr in prefab.GetComponentsInChildren<SkinnedMeshRenderer>(true)) {
                if (smr == null || smr.sharedMesh == null) continue;
                var path = AnimationUtility.CalculateTransformPath(smr.transform, prefab.transform);
                var mesh = smr.sharedMesh;
                for (var i = 0; i < mesh.blendShapeCount; i++) {
                    var shapeName = mesh.GetBlendShapeName(i);
                    if (!string.IsNullOrWhiteSpace(shapeName))
                        availability.AddBlendShape(path, shapeName);
                }
            }
            foreach (var tr in prefab.GetComponentsInChildren<Transform>(true)) {
                if (tr == null || tr == prefab.transform) continue;
                var path = AnimationUtility.CalculateTransformPath(tr, prefab.transform);
                availability.AddObject(path);
            }
            return availability;
        }

        static bool HasFaceEmoBranchAnimation(SerializableBranch branch) {
            return branch != null && (branch.BaseAnimation != null || branch.LeftHandAnimation != null ||
                                      branch.RightHandAnimation != null || branch.BothHandsAnimation != null);
        }

        static void AddFaceEmoBranchExpressionCandidates(
            string modeId, string modeDisplay, SerializableMode mode, List<ExpressionPresetCandidate> candidates) {
            if (mode == null || mode.Branches == null) return;
            for (var branchIndex = 0; branchIndex < mode.Branches.Count; branchIndex++) {
                var branch = mode.Branches[branchIndex];
                if (!HasFaceEmoBranchAnimation(branch)) continue;
                var animationRefs = new[] {
                    branch.BaseAnimation, branch.LeftHandAnimation,
                    branch.RightHandAnimation, branch.BothHandsAnimation,
                };
                var labels = new[] { "Base", "Left", "Right", "Both" };
                var bindings = new List<ExpressionBinding>();
                var resolvedClipNames = new List<string>();
                var error = "";
                for (var refIndex = 0; refIndex < animationRefs.Length; refIndex++) {
                    var animationRef = animationRefs[refIndex];
                    if (animationRef == null) continue;
                    var clip = ResolveFaceEmoExpressionClip(animationRef, out var clipReason);
                    if (clip == null) {
                        if (string.IsNullOrWhiteSpace(error))
                            error = labels[refIndex] + "アニメーションを読み込めません: " +
                                (string.IsNullOrWhiteSpace(clipReason) ? "表情アニメーションの参照先が見つかりません" : clipReason);
                        continue;
                    }
                    if (!string.IsNullOrWhiteSpace(clip.name)) resolvedClipNames.Add(clip.name.Trim());
                    if (!string.IsNullOrWhiteSpace(error)) continue;
                    if (!TryExtractFaceEmoClipBindings(clip, out var clipBindings, out var bindingReason)) {
                        if (string.IsNullOrWhiteSpace(error))
                            error = labels[refIndex] + "アニメーションの切り替えカーブを抽出できません: " +
                                (string.IsNullOrWhiteSpace(bindingReason) ? "表情アニメーションに切り替えカーブがありません" : bindingReason);
                        continue;
                    }
                    bindings.AddRange(clipBindings);
                }
                var display = resolvedClipNames.FirstOrDefault();
                if (string.IsNullOrWhiteSpace(display))
                    display = modeDisplay + " " + (branchIndex + 1);
                var candidate = new ExpressionPresetCandidate {
                    id = modeId + "_branch_" + (branchIndex + 1),
                    display_name = display,
                    change_default_face = false,
                };
                if (!string.IsNullOrWhiteSpace(error))
                    candidate.source_error = error;
                else if (bindings.Count == 0)
                    candidate.source_error = "表情アニメーションの切り替えカーブを抽出できません";
                else
                    candidate.bindings = bindings;
                candidates.Add(candidate);
            }
        }

        static List<ExpressionPresetCandidate> BuildFaceEmoExpressionCandidates(
            GameObject savedPrefab, FaceEmoSetupResult faceEmoSetup, out string unavailableReason) {
            unavailableReason = "";
            var menu = faceEmoSetup != null && faceEmoSetup.Project != null
                ? faceEmoSetup.Project.SerializableMenu
                : null;
            if (menu == null && savedPrefab != null) {
                menu = savedPrefab.GetComponentsInChildren<MenuRepositoryComponent>(true)
                    .Where(r => r != null && r.SerializableMenu != null)
                    .Select(r => r.SerializableMenu)
                    .FirstOrDefault();
            }
            if (faceEmoSetup == null || faceEmoSetup.Launcher == null || menu == null || menu.Registered == null) {
                unavailableReason = "Face Emoが初期化されていないため表情プリセットを取得できません";
                return null;
            }
            var entries = new List<FaceEmoModeEntry>();
            CollectFaceEmoModes(menu.Registered, entries);
            var candidates = new List<ExpressionPresetCandidate>();
            for (var i = 0; i < entries.Count; i++) {
                var entry = entries[i];
                var mode = entry.mode;
                var modeId = string.IsNullOrWhiteSpace(entry.id) ? "mode_" + (i + 1) : entry.id;
                var rawDisplay = (mode.DisplayName ?? "").Trim();
                var hasBranchAnimationRefs = !mode.ChangeDefaultFace && mode.Branches != null &&
                    mode.Branches.Any(b => b != null && HasFaceEmoBranchAnimation(b));
                if (hasBranchAnimationRefs) {
                    var branchModeDisplay = KaihenExpressionPreset.ResolveDisplayName(
                        rawDisplay, "", mode.UseAnimationNameAsDisplayName, mode.ChangeDefaultFace);
                    if (string.IsNullOrWhiteSpace(branchModeDisplay))
                        branchModeDisplay = "名称未設定の表情";
                    AddFaceEmoBranchExpressionCandidates(modeId, branchModeDisplay, mode, candidates);
                    continue;
                }
                var clipReason = "";
                var clip = mode.Animation != null
                    ? ResolveFaceEmoExpressionClip(mode.Animation, out clipReason)
                    : null;
                if (mode.Animation == null) clipReason = "表情アニメーションが未設定です";
                var display = KaihenExpressionPreset.ResolveDisplayName(
                    rawDisplay, clip != null ? clip.name : "", mode.UseAnimationNameAsDisplayName, mode.ChangeDefaultFace);
                if (string.IsNullOrWhiteSpace(display) && clip != null && !string.IsNullOrWhiteSpace(clip.name))
                    display = clip.name.Trim();
                if (string.IsNullOrWhiteSpace(display))
                    display = mode.ChangeDefaultFace ? FaceEmoNeutralModeDisplayName : "名称未設定の表情";
                var candidate = new ExpressionPresetCandidate {
                    id = modeId,
                    display_name = display,
                    change_default_face = mode.ChangeDefaultFace,
                };
                if (clip == null) {
                    if (!mode.ChangeDefaultFace)
                        candidate.source_error = string.IsNullOrWhiteSpace(clipReason) ? "表情アニメーションが未設定です" : clipReason;
                } else if (!TryExtractFaceEmoClipBindings(clip, out var bindings, out var bindingReason)) {
                    candidate.source_error = bindingReason;
                } else {
                    candidate.bindings = bindings;
                }
                candidates.Add(candidate);
            }
            return candidates;
        }

        static bool TryResolveExpressionTarget(GameObject root, string path, out Transform target) {
            target = null;
            if (root == null) return false;
            var normalized = KaihenExpressionPreset.NormalizePath(path);
            if (string.IsNullOrEmpty(normalized)) {
                target = root.transform;
                return true;
            }
            target = root.transform.Find(normalized);
            if (target != null) return true;
            try {
                return TryResolveUniqueChild(root, normalized, allowSelf: true, out target);
            } catch {
                target = null;
                return false;
            }
        }

        static bool TryResolvePresetBindings(
            GameObject clone, List<ExpressionBinding> bindings,
            out List<ResolvedExpressionBinding> resolved, out string reason) {
            resolved = new List<ResolvedExpressionBinding>();
            reason = "";
            if (bindings == null || bindings.Count == 0) {
                reason = "切り替え設定がありません";
                return false;
            }
            foreach (var binding in bindings) {
                if (binding == null) {
                    reason = "空の切り替え設定があります";
                    return false;
                }
                var path = KaihenExpressionPreset.NormalizePath(binding.path);
                if (binding.kind == "blendshape") {
                    if (string.IsNullOrWhiteSpace(binding.name)) {
                        reason = "BlendShape名が空です";
                        return false;
                    }
                    SkinnedMeshRenderer smr = null;
                    if (!string.IsNullOrEmpty(path)) {
                        if (!TryResolveExpressionTarget(clone, path, out var tr)) {
                            reason = "BlendShape対象が見つかりません: " + path;
                            return false;
                        }
                        smr = tr.GetComponent<SkinnedMeshRenderer>();
                    } else {
                        var candidates = clone.GetComponentsInChildren<SkinnedMeshRenderer>(true)
                            .Where(r => r != null && r.sharedMesh != null &&
                                        r.sharedMesh.GetBlendShapeIndex(binding.name) >= 0)
                            .ToArray();
                        if (candidates.Length == 1) smr = candidates[0];
                    }
                    if (smr == null || smr.sharedMesh == null) {
                        reason = "BlendShape対象のSkinnedMeshRendererが見つかりません: " + (string.IsNullOrEmpty(path) ? binding.name : path);
                        return false;
                    }
                    var index = smr.sharedMesh.GetBlendShapeIndex(binding.name);
                    if (index < 0) {
                        reason = "BlendShapeが見つかりません: " + binding.name + " (" + (string.IsNullOrEmpty(path) ? "(ルート)" : path) + ")";
                        return false;
                    }
                    resolved.Add(new ResolvedExpressionBinding {
                        kind = "blendshape", path = path, name = binding.name, value = binding.value,
                        enabled = true, smr = smr, shapeIndex = index,
                    });
                } else if (binding.kind == "toggle") {
                    if (string.IsNullOrEmpty(path) || !TryResolveExpressionTarget(clone, path, out var tr) || tr == clone.transform) {
                        reason = "切替対象が見つかりません: " + path;
                        return false;
                    }
                    resolved.Add(new ResolvedExpressionBinding {
                        kind = "toggle", path = path, name = "", value = 0f, enabled = binding.enabled,
                        toggleObject = tr.gameObject,
                    });
                } else {
                    reason = "未対応の切り替え種別です: " + (binding.kind ?? "");
                    return false;
                }
            }
            return resolved.Count > 0;
        }

        static bool TryCaptureExpressionCloneRender(PreviewRenderUtility util, string outPath, out string reason) {
            reason = "";
            Texture2D captured = null;
            Texture2D readable = null;
            try {
                util.BeginStaticPreview(new Rect(0, 0, 512, 512));
                util.camera.Render();
                captured = util.EndStaticPreview();
                if (captured == null) {
                    reason = "レンダリング結果を取得できませんでした";
                    return false;
                }
                readable = MakeReadableTexture(captured);
                if (readable == null) {
                    reason = "レンダリング画像を読み込めませんでした";
                    return false;
                }
                if (!TextureHasVisibleContent(readable)) {
                    reason = "描画対象が写っていないため画像を保存しませんでした";
                    return false;
                }
                Directory.CreateDirectory(Path.GetDirectoryName(outPath));
                File.WriteAllBytes(outPath + ".tmp", readable.EncodeToPNG());
                if (File.Exists(outPath)) File.Delete(outPath);
                File.Move(outPath + ".tmp", outPath);
                return true;
            } catch (Exception ex) {
                reason = "画像保存に失敗しました: " + ex.GetType().Name;
                return false;
            } finally {
                if (readable != null) UnityEngine.Object.DestroyImmediate(readable);
                if (captured != null) UnityEngine.Object.DestroyImmediate(captured);
            }
        }

        static void DeletePreviewFileQuietly(string absolutePath) {
            if (string.IsNullOrEmpty(absolutePath)) return;
            try {
                if (File.Exists(absolutePath)) File.Delete(absolutePath);
            } catch { }
        }

        static ExpressionPresetResult ToExpressionPresetResult(
            ExpressionPresetCandidate preset, string previewPath) {
            var overrides = new List<ExpressionOverrideResult>();
            foreach (var binding in preset.bindings ?? new List<ExpressionBinding>()) {
                if (binding == null) continue;
                if (binding.kind == "blendshape") {
                    overrides.Add(new ExpressionOverrideResult {
                        kind = "blendshape",
                        target_path = KaihenExpressionPreset.NormalizePath(binding.path),
                        name = binding.name ?? "",
                        value = binding.value,
                        enabled = true,
                    });
                } else if (binding.kind == "toggle") {
                    overrides.Add(new ExpressionOverrideResult {
                        kind = "toggle",
                        target_path = KaihenExpressionPreset.NormalizePath(binding.path),
                        name = "",
                        value = 0f,
                        enabled = binding.enabled,
                    });
                }
            }
            return new ExpressionPresetResult {
                id = preset.id ?? "",
                display_name = KaihenExpressionPreset.SanitizeDisplayName(preset.display_name ?? ""),
                preview_path = previewPath,
                overrides = overrides.ToArray(),
            };
        }

        // Item 212: captures a neutral face close-up and real Face Emo expression
        // presets from one temporary in-memory prefab clone. Every capture reuses
        // the same face framing and lights, and every BlendShape/Toggle change is
        // restored. The saved Prefab, CAU setting, and history are never edited,
        // and these image paths never enter the 4-angle QA metrics.
        static ExpressionPreviewCapture RenderExpressionPreviews(
            GameObject savedPrefab, FaceEmoSetupResult faceEmoSetup,
            string selectionId, string projectRoot) {
            var capture = new ExpressionPreviewCapture();
            var skipped = new List<string>();
            Action<string[]> setSkipped = items => { capture.skipped_reasons = items ?? Array.Empty<string>(); };
            if (SystemInfo.graphicsDeviceType == UnityEngine.Rendering.GraphicsDeviceType.Null) {
                capture.reason = "ヘッドレス環境（GPU無効）のため表情プレビュー画像を生成しませんでした";
                setSkipped(Array.Empty<string>());
                return capture;
            }
            var candidates = BuildFaceEmoExpressionCandidates(savedPrefab, faceEmoSetup, out var unavailableReason);
            if (candidates == null) {
                capture.reason = string.IsNullOrWhiteSpace(unavailableReason)
                    ? "Face Emoが初期化されていないため表情プリセットを取得できません"
                    : unavailableReason;
                setSkipped(Array.Empty<string>());
                return capture;
            }
            var plan = KaihenExpressionPreset.BuildPlan(candidates, BuildExpressionAvailability(savedPrefab));
            skipped.AddRange(plan.skipped_reasons ?? new List<string>());
            if (plan.presets == null || plan.presets.Count == 0) {
                capture.reason = string.IsNullOrWhiteSpace(plan.reason)
                    ? "利用できる表情プリセットがありません"
                    : plan.reason;
                setSkipped(skipped.ToArray());
                return capture;
            }

            PreviewRenderUtility util = null;
            GameObject clone = null;
            var originalShapes = new List<(SkinnedMeshRenderer smr, int index, float value)>();
            var originalToggles = new List<(GameObject go, bool active)>();
            var writtenPaths = new List<string>();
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
                clone = util.InstantiatePrefabInScene(savedPrefab);
                if (clone == null) {
                    capture.reason = "表情プレビュー用の一時クローンを作成できませんでした";
                    setSkipped(skipped.ToArray());
                    return capture;
                }
                foreach (var smr in clone.GetComponentsInChildren<SkinnedMeshRenderer>(false)) {
                    if (smr != null) smr.updateWhenOffscreen = true;
                }
                var animator = clone.GetComponent<Animator>() ?? clone.GetComponentInChildren<Animator>(true);
                Transform head = null;
                if (animator != null && animator.isHuman) {
                    try { head = animator.GetBoneTransform(HumanBodyBones.Head); } catch { head = null; }
                }
                if (head == null) {
                    capture.reason = "顔ボーン（Head）が見つからないため表情プレビューを生成できません";
                    setSkipped(skipped.ToArray());
                    return capture;
                }
                if (!ComputeVisibleAvatarBounds(clone, requireActive: true, predicate: null, out var avatarBounds) &&
                    !ComputeVisibleAvatarBounds(clone, requireActive: false, predicate: null, out avatarBounds)) {
                    capture.reason = "描画対象のバウンディングを計算できないため表情プレビューを生成できません";
                    setSkipped(skipped.ToArray());
                    return capture;
                }
                if (!KaihenExpressionPreset.TryComputeFaceCloseUp(
                    avatarBounds.min.x, avatarBounds.min.y, avatarBounds.min.z,
                    avatarBounds.max.x, avatarBounds.max.y, avatarBounds.max.z,
                    head.position.x, head.position.y, head.position.z,
                    out var faceView, out var faceError)) {
                    capture.reason = string.IsNullOrWhiteSpace(faceError)
                        ? "顔アップの構図を計算できませんでした"
                        : faceError;
                    setSkipped(skipped.ToArray());
                    return capture;
                }
                util.cameraFieldOfView = faceView.fov_degrees;
                var viewDir = new Vector3(faceView.view_dir_x, faceView.view_dir_y, faceView.view_dir_z).normalized;
                var focusPoint = new Vector3(faceView.center_x, faceView.center_y, faceView.center_z);
                util.camera.transform.position = focusPoint + viewDir * faceView.camera_distance;
                util.camera.transform.LookAt(focusPoint);

                var resolvedPresets = new List<(ExpressionPresetCandidate preset, List<ResolvedExpressionBinding> bindings)>();
                var shapeSeen = new HashSet<string>(StringComparer.Ordinal);
                var toggleSeen = new HashSet<int>();
                foreach (var preset in plan.presets) {
                    if (!TryResolvePresetBindings(clone, preset.bindings, out var resolved, out var bindingError)) {
                        skipped.Add("表情「" + KaihenExpressionPreset.SanitizeDisplayName(preset.display_name ?? "") +
                            "」のプレビューをスキップ: " + bindingError);
                        continue;
                    }
                    resolvedPresets.Add((preset, resolved));
                    foreach (var binding in resolved) {
                        if (binding.smr != null) {
                            var key = binding.smr.GetInstanceID() + "#" + binding.shapeIndex;
                            if (shapeSeen.Add(key))
                                originalShapes.Add((binding.smr, binding.shapeIndex, binding.smr.GetBlendShapeWeight(binding.shapeIndex)));
                        } else if (binding.toggleObject != null) {
                            if (toggleSeen.Add(binding.toggleObject.GetInstanceID()))
                                originalToggles.Add((binding.toggleObject, binding.toggleObject.activeSelf));
                        }
                    }
                }
                if (resolvedPresets.Count == 0) {
                    capture.reason = "表情プレビューに使える切り替え対象が見つかりませんでした";
                    setSkipped(skipped.ToArray());
                    return capture;
                }
                void ResetExpressionBaseline() {
                    foreach (var item in originalShapes) item.smr.SetBlendShapeWeight(item.index, 0f);
                    foreach (var item in originalToggles) item.go.SetActive(item.active);
                }

                ResetExpressionBaseline();
                var faceRel = KaihenExpressionPreset.FacePreviewRelativePath(selectionId);
                var faceAbs = Path.Combine(projectRoot, faceRel);
                if (!TryCaptureExpressionCloneRender(util, faceAbs, out var faceCaptureReason)) {
                    DeletePreviewFileQuietly(faceAbs);
                    capture.reason = string.IsNullOrWhiteSpace(faceCaptureReason)
                        ? "顔アップ画像を生成できませんでした"
                        : "顔アップ画像を生成できませんでした: " + faceCaptureReason;
                    setSkipped(skipped.ToArray());
                    return capture;
                }
                writtenPaths.Add(faceAbs);
                var renderedPresets = new List<ExpressionPresetResult>();
                var index = 0;
                foreach (var (preset, bindings) in resolvedPresets) {
                    index++;
                    var presetName = KaihenExpressionPreset.SanitizeDisplayName(preset.display_name ?? "");
                    ResetExpressionBaseline();
                    foreach (var binding in bindings) {
                        if (binding.smr != null) {
                            binding.smr.SetBlendShapeWeight(binding.shapeIndex, binding.value);
                        } else if (binding.toggleObject != null) {
                            binding.toggleObject.SetActive(binding.enabled);
                        }
                    }
                    var rel = KaihenExpressionPreset.ExpressionPreviewRelativePath(selectionId, index);
                    var abs = Path.Combine(projectRoot, rel);
                    if (TryCaptureExpressionCloneRender(util, abs, out var renderReason)) {
                        writtenPaths.Add(abs);
                        renderedPresets.Add(ToExpressionPresetResult(preset, rel));
                    } else {
                        DeletePreviewFileQuietly(abs);
                        skipped.Add("表情「" + presetName + "」のプレビュー画像を生成できませんでした: " +
                            (string.IsNullOrWhiteSpace(renderReason) ? "描画に失敗しました" : renderReason));
                    }
                }
                if (renderedPresets.Count == 0) {
                    foreach (var path in writtenPaths) DeletePreviewFileQuietly(path);
                    capture.face_preview_path = "";
                    capture.presets = Array.Empty<ExpressionPresetResult>();
                    capture.reason = "表情プレビュー画像を生成できませんでした" +
                        (skipped.Count > 0 ? ": " + string.Join(" / ", skipped.Take(3)) : "");
                    setSkipped(skipped.ToArray());
                    return capture;
                }
                capture.face_preview_path = faceRel;
                capture.presets = renderedPresets.ToArray();
                capture.status = renderedPresets.Count == resolvedPresets.Count && skipped.Count == 0 ? "rendered" : "partial";
                capture.reason = capture.status == "rendered"
                    ? ""
                    : "一部の表情プレビューを生成できませんでした" +
                      (skipped.Count > 0 ? ": " + string.Join(" / ", skipped.Take(3)) : "");
                setSkipped(skipped.ToArray());
                return capture;
            } catch (Exception ex) {
                foreach (var path in writtenPaths) DeletePreviewFileQuietly(path);
                capture.face_preview_path = "";
                capture.presets = Array.Empty<ExpressionPresetResult>();
                capture.status = "unavailable";
                capture.reason = "表情プレビュー生成中にエラーが発生しました: " + ex.GetType().Name + ": " + ex.Message;
                setSkipped(skipped.ToArray());
                return capture;
            } finally {
                RestoreExpressionOriginalsSafe(originalShapes, originalToggles);
                if (clone != null) UnityEngine.Object.DestroyImmediate(clone);
                if (util != null) util.Cleanup();
            }
        }

        static void RestoreExpressionOriginalsSafe(
            List<(SkinnedMeshRenderer smr, int index, float value)> originalShapes,
            List<(GameObject go, bool active)> originalToggles) {
            if (originalShapes != null) {
                foreach (var item in originalShapes) {
                    if (item.smr != null) {
                        try { item.smr.SetBlendShapeWeight(item.index, item.value); } catch { }
                    }
                }
            }
            if (originalToggles != null) {
                foreach (var item in originalToggles) {
                    if (item.go != null) {
                        try { item.go.SetActive(item.active); } catch { }
                    }
                }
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

        static bool IsLikelyArmaturePath(string relPath) {
            if (string.IsNullOrEmpty(relPath)) return false;
            return relPath.Equals("Armature", StringComparison.OrdinalIgnoreCase) ||
                   relPath.StartsWith("Armature/", StringComparison.OrdinalIgnoreCase) ||
                   relPath.IndexOf("/Armature/", StringComparison.OrdinalIgnoreCase) >= 0;
        }

        static float[] SafeVec3Array(Vector3 v) => new[] {
            (float.IsNaN(v.x) || float.IsInfinity(v.x)) ? 0f : v.x,
            (float.IsNaN(v.y) || float.IsInfinity(v.y)) ? 0f : v.y,
            (float.IsNaN(v.z) || float.IsInfinity(v.z)) ? 0f : v.z,
        };

        internal static bool IsRunningBatchInspect;

        public static void InspectPrefabs() {
            var data = Path.Combine(Directory.GetParent(Application.dataPath).FullName, "Library/KaihenFactory");
            var reqPath = Path.Combine(data, "inspect-request.json");
            var req = JsonUtility.FromJson<InspectRequest>(File.ReadAllText(reqPath));
            var targets = req?.targets ?? Array.Empty<InspectTarget>();
            if (targets.Any(t => AssetDatabase.LoadAssetAtPath<GameObject>(t.asset_path) == null)) {
                try {
                    IsRunningBatchInspect = true;
                    AssetDatabase.Refresh(ImportAssetOptions.ForceSynchronousImport);
                } finally {
                    IsRunningBatchInspect = false;
                }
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
                    renderer_nodes = Array.Empty<RendererNode>(),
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
                    var nonArmatureAttachables = new List<string>();
                    var armatureAttachables = new List<string>();
                    var seenAttach = new HashSet<string>(StringComparer.Ordinal);
                    foreach (var tr in prefab.GetComponentsInChildren<Transform>(true)) {
                        if (tr.gameObject != prefab) {
                            if (PrefabUtility.IsAnyPrefabInstanceRoot(tr.gameObject)) {
                                var src = PrefabUtility.GetCorrespondingObjectFromSource(tr.gameObject);
                                var sp = src != null ? AssetDatabase.GetAssetPath(src) : "";
                                if (!string.IsNullOrEmpty(sp)) nested.Add(NormalizeInspectPath(sp, t.source_kind));
                            }
                            var rel = AnimationUtility.CalculateTransformPath(tr, prefab.transform);
                            if (!string.IsNullOrEmpty(rel) && seenAttach.Add(rel)) {
                                if (IsLikelyArmaturePath(rel)) {
                                    if (armatureAttachables.Count < 160) armatureAttachables.Add(rel);
                                } else {
                                    if (nonArmatureAttachables.Count < 160) nonArmatureAttachables.Add(rel);
                                }
                            }
                        }
                    }
                    var combinedAttachables = new List<string>(160);
                    combinedAttachables.AddRange(nonArmatureAttachables.Take(160));
                    if (combinedAttachables.Count < 160) {
                        combinedAttachables.AddRange(armatureAttachables.Take(160 - combinedAttachables.Count));
                    }
                    item.nested_prefabs = nested.ToArray();
                    item.attachable_paths = combinedAttachables.ToArray();

                    const int maxBlendShapes = 400;
                    var orderedSmrs = smrs
                        .Where(s => s != null && s.sharedMesh != null)
                        .OrderBy(s => HasChestOrShrinkBlendshape(s) ? 0
                            : (string.Equals(s.name, "Body", StringComparison.Ordinal) ? 2 : 1))
                        .ToArray();
                    var primaryShapes = new List<string>();
                    var secondaryShapes = new List<string>();
                    var vrcShapes = new List<string>();
                    var seenShapes = new HashSet<string>(StringComparer.Ordinal);
                    foreach (var smr in orderedSmrs) {
                        var cnt = smr.sharedMesh.blendShapeCount;
                        for (var i = 0; i < cnt; i++) {
                            var nm = smr.sharedMesh.GetBlendShapeName(i);
                            if (string.IsNullOrWhiteSpace(nm) || nm.Contains("---")) continue;
                            if (!seenShapes.Add(nm)) continue;
                            if (nm.StartsWith("vrc.", StringComparison.OrdinalIgnoreCase)) {
                                if (vrcShapes.Count < maxBlendShapes) vrcShapes.Add(nm);
                            } else if (IsProtectedNonBodyBlendshape(nm)) {
                                if (secondaryShapes.Count < maxBlendShapes) secondaryShapes.Add(nm);
                            } else {
                                if (primaryShapes.Count < maxBlendShapes) primaryShapes.Add(nm);
                            }
                        }
                    }
                    var bshapes = new List<string>(maxBlendShapes);
                    bshapes.AddRange(primaryShapes.Take(maxBlendShapes));
                    if (bshapes.Count < maxBlendShapes) {
                        bshapes.AddRange(secondaryShapes.Take(maxBlendShapes - bshapes.Count));
                    }
                    if (bshapes.Count < maxBlendShapes) {
                        bshapes.AddRange(vrcShapes.Take(maxBlendShapes - bshapes.Count));
                    }
                    item.blendshapes = bshapes.ToArray();

                    var mats = new List<string>();
                    var seenMats = new HashSet<string>(StringComparer.Ordinal);
                    var rendererNodes = new List<RendererNode>();
                    foreach (var r in prefab.GetComponentsInChildren<Renderer>(true)) {
                        if (r == null) continue;
                        var matNames = new List<string>();
                        var shaderNames = new List<string>();
                        var missingMatSlots = 0;
                        if (r.sharedMaterials != null) {
                            foreach (var m in r.sharedMaterials) {
                                if (m == null) {
                                    missingMatSlots++;
                                    continue;
                                }
                                if (!string.IsNullOrEmpty(m.name)) {
                                    matNames.Add(m.name);
                                    if (seenMats.Add(m.name) && mats.Count < 100) mats.Add(m.name);
                                }
                                if (m.shader != null && !string.IsNullOrEmpty(m.shader.name)) {
                                    shaderNames.Add(m.shader.name);
                                }
                            }
                        }
                        var relPath = AnimationUtility.CalculateTransformPath(r.transform, prefab.transform);
                        var nodePath = string.IsNullOrEmpty(relPath) ? r.gameObject.name : relPath;
                        var vtxCount = 0;
                        var boneCount = 0;
                        var nullBoneCount = 0;
                        if (r is SkinnedMeshRenderer rSmr) {
                            if (rSmr.sharedMesh != null) vtxCount = rSmr.sharedMesh.vertexCount;
                            if (rSmr.bones != null) {
                                boneCount = rSmr.bones.Length;
                                nullBoneCount = rSmr.bones.Count(b => b == null);
                            }
                        } else if (r is MeshRenderer) {
                            var mf = r.GetComponent<MeshFilter>();
                            if (mf != null && mf.sharedMesh != null) vtxCount = mf.sharedMesh.vertexCount;
                        }
                        TryGetRendererWorldBounds(r, out var rb);
                        rendererNodes.Add(new RendererNode {
                            path = nodePath,
                            name = r.gameObject.name,
                            renderer_type = r.GetType().Name,
                            active = IsActiveInHierarchy(r.transform, prefab.transform) && r.enabled,
                            material_names = matNames.ToArray(),
                            shader_names = shaderNames.Distinct(StringComparer.Ordinal).ToArray(),
                            vertex_count = vtxCount,
                            bone_count = boneCount,
                            null_bone_count = nullBoneCount,
                            missing_material_slots = missingMatSlots,
                            bounds_center = SafeVec3Array(rb.center),
                            bounds_size = SafeVec3Array(rb.size),
                        });
                    }
                    item.materials = mats.ToArray();
                    item.renderer_nodes = rendererNodes.ToArray();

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

        static readonly Regex ModBaseClothPattern = new Regex(
            @"(^|[^a-z0-9])(cloth|clothes|clothing|costume|dress|wear|outerwear|underwear|inner|bra|brassiere|panties|panty|under|bikini|swimsuit|swimwear|shirt|blouse|top|tops|skirt|pants|buggypants|hakama|trousers|shorts|shoe|shoes|boot|boots|sneakers|sandal|sandals|heel|heels|sock|socks|sox|stocking|stockings|tights|garter|glove|gloves|globes|armwarmer|legwarmer|jacket|coat|hoodie|parka|cardigan|bolero|sweater|apron|onepiece|pajama|pajamas|lingerie|uniform|sailor|blazer|vest|collar|tie|necktie|bowtie|choker|ribbon|bow|hat|cap|beret|crown|hairpin|hairband|headband|headwear|clip|earring|flowerring|glasses|goggle|goggles|bag|pouch|belt|strap|frill|lace|cape|cloak|scarf|muffler|petticoat|camisole|acc|acce|accessory|kamikazari|kazari|fukukazari|furappe|frappe|corset|overalls|kimono|yukata|maid)([^a-z0-9]|$)|buggypants|outerwear|brassiere|sneakers|kamikazari|fukukazari|衣装|服|下着|ブラ|パンツ|スカート|シャツ|靴下|靴|ブーツ|帽子|リボン|装飾|アクセ|チョーカー|袴|髪飾り",
            RegexOptions.IgnoreCase | RegexOptions.Compiled);

        static bool IsUnderAnyAttached(Transform tr, GameObject[] attachedItems) =>
            attachedItems != null && attachedItems.Any(it => it != null && tr.IsChildOf(it.transform));

        static string NormalizeNodePath(Transform tr, Transform root) {
            var rel = AnimationUtility.CalculateTransformPath(tr, root);
            return string.IsNullOrEmpty(rel) ? tr.gameObject.name : rel.Replace('\\', '/');
        }

        static string[] SplitCamelAndTokens(string value) {
            var spaced = Regex.Replace(value ?? "", @"([a-z])([A-Z])", "$1 $2");
            return new[] { value ?? "", spaced };
        }

        static bool IsLikelyClothingRenderer(string relPath, string leafName) {
            foreach (var s in SplitCamelAndTokens(relPath + " " + leafName)) {
                if (ModBaseClothPattern.IsMatch(s)) return true;
            }
            return false;
        }

        static bool HasBrokenSkinBones(SkinnedMeshRenderer smr) {
            if (smr == null || smr.sharedMesh == null) return true;
            var mesh = smr.sharedMesh;
            if (mesh.vertexCount <= 0) return false;
            var weights = mesh.boneWeights;
            if (weights == null || weights.Length == 0) return false;
            var bones = smr.bones;
            if (bones == null || bones.Length == 0) return true;
            var isNull = new bool[bones.Length];
            var anyNull = false;
            for (var i = 0; i < bones.Length; i++) {
                if (bones[i] == null) {
                    isNull[i] = true;
                    anyNull = true;
                }
            }
            if (!anyNull) return false;
            // Official ModBase prefabs and MochiFitter outputs can keep unused null slots in smr.bones;
            // only flag null/out-of-range bones that actually carry non-zero vertex skin weight.
            const float minWeight = 0.001f;
            for (var v = 0; v < weights.Length; v++) {
                var bw = weights[v];
                if (bw.weight0 > minWeight && (bw.boneIndex0 < 0 || bw.boneIndex0 >= isNull.Length || isNull[bw.boneIndex0])) return true;
                if (bw.weight1 > minWeight && (bw.boneIndex1 < 0 || bw.boneIndex1 >= isNull.Length || isNull[bw.boneIndex1])) return true;
                if (bw.weight2 > minWeight && (bw.boneIndex2 < 0 || bw.boneIndex2 >= isNull.Length || isNull[bw.boneIndex2])) return true;
                if (bw.weight3 > minWeight && (bw.boneIndex3 < 0 || bw.boneIndex3 >= isNull.Length || isNull[bw.boneIndex3])) return true;
            }
            return false;
        }

        static void EvaluateVisualQuality(
            GameObject instance, Job job, GameObject[] attachedItems, bool[] sourceItemHasMesh,
            string[] modBaseAppliedRemovals, PreviewQaMetrics qaMetrics,
            string previewStatus, string[] previewPaths, float maxPosDelta, float maxRotDelta,
            List<string> warnings, List<string> validationErrors,
            out string qaStatus, out string qaSummary, out VisualQaCheck[] qaChecks,
            out string[] modBaseRemainingActive) {
            var checks = new List<VisualQaCheck>();
            var remainingBaseList = new List<string>();
            var hasCritical = validationErrors.Count > 0;
            var hasWarning = false;

            void AddCheck(string code, string severity, string summary, string metric = "") {
                checks.Add(new VisualQaCheck { code = code, severity = severity, summary = summary, metric = metric });
                if (severity == "critical") hasCritical = true;
                else if (severity == "warning") hasWarning = true;
            }

            // Deterministic pre-upload shape-key verification. This runs before CAU
            // registration and does not rely on 4-angle image metrics.
            foreach (var shapeIssue in KaihenBlendshape.EvaluateConsistency(
                instance, attachedItems,
                (smr, shape) => IsExplicitBlendShapeOverride(job.overrides, smr, instance, shape))) {
                AddCheck(shapeIssue.code, shapeIssue.severity, shapeIssue.summary, shapeIssue.metric);
            }

            var explicitKeepSet = new HashSet<string>(StringComparer.Ordinal);
            if (job.mod_base_keep_objects != null) {
                foreach (var k in job.mod_base_keep_objects) {
                    if (!string.IsNullOrWhiteSpace(k)) explicitKeepSet.Add(k.Replace('\\', '/').Trim('/'));
                }
            }
            if (job.overrides != null) {
                foreach (var ov in job.overrides) {
                    if (ov != null && ov.kind == "toggle" && ov.enabled && !string.IsNullOrWhiteSpace(ov.target_path)) {
                        explicitKeepSet.Add(ov.target_path.Replace('\\', '/').Trim('/'));
                    }
                }
            }
            var intendedRemovedSet = new HashSet<string>(StringComparer.Ordinal);
            if (job.mod_base_remove_objects != null) {
                foreach (var r in job.mod_base_remove_objects) {
                    if (!string.IsNullOrWhiteSpace(r)) intendedRemovedSet.Add(r.Replace('\\', '/').Trim('/'));
                }
            }

            if (job.strip_base_clothing && attachedItems.Length > 0) {
                foreach (var r in instance.GetComponentsInChildren<Renderer>(true)) {
                    if (!IsRenderableMesh(r, requireActive: true) || IsUnderAnyAttached(r.transform, attachedItems)) continue;
                    var rel = NormalizeNodePath(r.transform, instance.transform);
                    var leaf = r.gameObject.name;
                    var isExplicitKeep = explicitKeepSet.Contains(rel) || explicitKeepSet.Contains(leaf);
                    if (isExplicitKeep) continue;
                    var shouldStrip = intendedRemovedSet.Contains(rel) || intendedRemovedSet.Contains(leaf) ||
                        ((job.mod_base_keep_objects == null || job.mod_base_keep_objects.Length == 0) &&
                         IsLikelyClothingRenderer(rel, leaf));
                    if (shouldStrip) remainingBaseList.Add(rel);
                }
                if (remainingBaseList.Count > 0) {
                    AddCheck("mod_base_clothing_remaining", "critical",
                        "着せ替え元の既定衣装・下着が有効のまま残っています: " + string.Join(", ", remainingBaseList.Take(6)),
                        $"count={remainingBaseList.Count}");
                }
            }

            var errorShaders = new List<string>();
            var ignoredNonRenderingMaterials = new List<string>();
            var materialIssueDetails = new List<KaihenVisualQa.MaterialIssueDetail>();
            var nullBoneRenderers = new List<string>();
            var activeRenderers = instance.GetComponentsInChildren<Renderer>(true)
                .Where(r => IsRenderableMesh(r, requireActive: true)).ToArray();
            foreach (var r in instance.GetComponentsInChildren<Renderer>(true)) {
                if (r == null || !r.gameObject.activeInHierarchy || !r.enabled) continue;
                if (IsHelperRenderer(r)) continue;
                var rel = NormalizeNodePath(r.transform, instance.transform);
                var mats = r.sharedMaterials;
                var hasNullMaterialSlot = mats == null || mats.Length == 0 || mats.Any(m => m == null);
                var hasInvalidShader = mats != null && mats.Any(m => m != null &&
                    (m.shader == null || m.shader.name == "Hidden/InternalErrorShader"));
                var isRenderableMesh = IsRenderableMesh(r, requireActive: true);
                var isParticleLike = r is ParticleSystemRenderer || r is TrailRenderer || r is LineRenderer;
                var scale = r.transform.lossyScale;
                var verdict = KaihenVisualQa.ClassifyMaterialIssue(
                    activeAndEnabled: true,
                    renderableMeshRenderer: isRenderableMesh,
                    particleLikeRenderer: isParticleLike,
                    zeroScale: KaihenVisualQa.IsEffectivelyZeroScale(scale.x, scale.y, scale.z),
                    hasNullMaterialSlot: hasNullMaterialSlot,
                    hasInvalidShader: hasInvalidShader);
                if (verdict == KaihenVisualQa.MaterialIssueVerdict.Critical) {
                    errorShaders.Add(rel);
                    var materialNames = new List<string>();
                    var shaderNames = new List<string>();
                    var materialAssetPaths = new List<string>();
                    var packageHints = new List<string>();
                    if (mats == null || mats.Length == 0) {
                        materialNames.Add("未設定");
                        shaderNames.Add("未設定");
                    } else {
                        foreach (var m in mats) {
                            if (m == null) {
                                materialNames.Add("未設定");
                                shaderNames.Add("未設定");
                                continue;
                            }
                            materialNames.Add(string.IsNullOrWhiteSpace(m.name) ? "名称未設定" : m.name);
                            shaderNames.Add(m.shader == null ? "シェーダーなし" : (m.shader.name ?? "シェーダーなし"));
                            var matPath = AssetDatabase.GetAssetPath(m);
                            if (!string.IsNullOrWhiteSpace(matPath)) {
                                materialAssetPaths.Add(matPath);
                                var hint = KaihenVisualQa.PackageHintFromAssetPath(matPath);
                                if (!string.IsNullOrWhiteSpace(hint)) packageHints.Add(hint);
                            }
                        }
                    }
                    if (packageHints.Count == 0) {
                        var hint = KaihenVisualQa.PackageHintFromAssetPath(rel);
                        if (!string.IsNullOrWhiteSpace(hint)) packageHints.Add(hint);
                    }
                    materialIssueDetails.Add(new KaihenVisualQa.MaterialIssueDetail {
                        RendererPath = rel,
                        MaterialNames = materialNames.ToArray(),
                        ShaderNames = shaderNames.ToArray(),
                        MaterialAssetPaths = materialAssetPaths.ToArray(),
                        PackageHint = string.Join(" / ", packageHints.Distinct().ToArray()),
                    });
                } else if (verdict == KaihenVisualQa.MaterialIssueVerdict.IgnoredNonRendering) {
                    ignoredNonRenderingMaterials.Add(rel);
                }
                if (isRenderableMesh && r is SkinnedMeshRenderer smr && HasBrokenSkinBones(smr)) {
                    nullBoneRenderers.Add(rel);
                }
            }
            var anim = instance.GetComponent<Animator>();
            if (anim == null || !anim.enabled || !anim.isHuman) {
                nullBoneRenderers.Add("Animator(missing_or_non_humanoid)");
            }
            if (errorShaders.Count > 0 || (qaMetrics.has_data && qaMetrics.max_magenta_ratio > 0.002f)) {
                var materialSummary = KaihenVisualQa.FormatMaterialIssueMessage(
                    materialIssueDetails.ToArray(),
                    errorShaders.Count,
                    qaMetrics.has_data ? qaMetrics.max_magenta_ratio : 0f);
                AddCheck("error_shader_or_missing_material", "critical",
                    materialSummary,
                    $"renderers={errorShaders.Count};magenta={qaMetrics.max_magenta_ratio:F4}");
            }
            if (ignoredNonRenderingMaterials.Count > 0) {
                AddCheck("non_rendering_material_ignored", "info",
                    "描画に寄与しない補助レンダラーの未設定マテリアルを重大エラーから除外しました: " +
                    string.Join(", ", ignoredNonRenderingMaterials.Take(5)),
                    $"renderers={ignoredNonRenderingMaterials.Count}");
            }
            if (nullBoneRenderers.Count > 0) {
                AddCheck("unbound_or_missing_bones", "critical",
                    "未バインドボーンまたは壊れたSkinnedMeshRendererを検出しました: " + string.Join(", ", nullBoneRenderers.Take(5)),
                    $"count={nullBoneRenderers.Count}");
            }

            var missingOutfits = new List<string>();
            for (var i = 0; i < attachedItems.Length; i++) {
                if (sourceItemHasMesh != null && i < sourceItemHasMesh.Length && !sourceItemHasMesh[i]) continue;
                var it = attachedItems[i];
                if (it == null || !it.GetComponentsInChildren<Renderer>(true).Any(r => IsRenderableMesh(r, requireActive: true))) {
                    missingOutfits.Add(it != null ? it.name : $"item#{i + 1}");
                }
            }
            if (missingOutfits.Count > 0) {
                AddCheck("missing_or_empty_outfit", "critical",
                    "装着アイテムの有効メッシュが存在しません: " + string.Join(", ", missingOutfits),
                    $"count={missingOutfits.Count}");
            }

            if (!ComputeVisibleAvatarBounds(instance, requireActive: true, null, out var totalBounds) ||
                totalBounds.size.y < 0.45f || totalBounds.size.y > 3.20f ||
                totalBounds.size.x > 2.60f || totalBounds.size.z > 2.60f) {
                AddCheck("bounds_out_of_range", "critical",
                    $"最終バウンディングサイズが異常です (W={totalBounds.size.x:F2}m, H={totalBounds.size.y:F2}m, D={totalBounds.size.z:F2}m)",
                    $"size={totalBounds.size.x:F2}x{totalBounds.size.y:F2}x{totalBounds.size.z:F2}");
            } else {
                var floorGap = Mathf.Abs(totalBounds.min.y - instance.transform.position.y);
                if (floorGap > 0.30f) {
                    AddCheck("avatar_floating_or_sunken", "critical",
                        $"アバターの接地高さに大きなズレがあります (gap={floorGap:F2}m)",
                        $"floorGap={floorGap:F3}");
                }
            }

            var hasBodyBounds = ComputeVisibleAvatarBounds(
                instance, requireActive: true, r => !IsUnderAnyAttached(r.transform, attachedItems), out var bodyBounds);
            var maxOutfitHeight = 0f;
            var hasCombinedOutfitBounds = false;
            var combinedOutfitBounds = new Bounds();
            if (hasBodyBounds) {
                for (var i = 0; i < attachedItems.Length; i++) {
                    var it = attachedItems[i];
                    if (it == null) continue;
                    if (!ComputeVisibleAvatarBounds(
                        instance, requireActive: true, r => r.transform.IsChildOf(it.transform), out var ob)) continue;
                    maxOutfitHeight = Mathf.Max(maxOutfitHeight, ob.size.y);
                    if (!hasCombinedOutfitBounds) {
                        combinedOutfitBounds = ob;
                        hasCombinedOutfitBounds = true;
                    } else {
                        combinedOutfitBounds.Encapsulate(ob);
                    }
                    var expanded = new Bounds(bodyBounds.center, bodyBounds.size + Vector3.one * 0.50f);
                    var distToBody = Mathf.Sqrt(bodyBounds.SqrDistance(ob.center));
                    if (!expanded.Intersects(ob) && distToBody > 0.65f) {
                        AddCheck("outfit_detached_bounds", "critical",
                            $"装着アイテム '{it.name}' が本体から大きく離れています ({distToBody:F2}m)",
                            $"dist={distToBody:F3}");
                    } else if (!bodyBounds.Intersects(ob) && distToBody > 0.32f) {
                        AddCheck("outfit_offset_suspect", "warning",
                            $"装着位置が本体からやや離れています ({it.name}: {distToBody:F2}m)",
                            $"dist={distToBody:F3}");
                    }
                }
            }

            if (maxPosDelta > 0.35f || maxRotDelta > 45.0f) {
                AddCheck("retarget_bone_delta_critical", "critical",
                    $"MochiFitterボーン偏差が許容限界を超過しました (pos={maxPosDelta:F3}m, rot={maxRotDelta:F1}deg)",
                    $"maxPos={maxPosDelta:F3};maxRot={maxRotDelta:F1}");
            } else if (maxPosDelta > 0.10f || maxRotDelta > 15.0f) {
                AddCheck("retarget_bone_delta_suspect", "warning",
                    $"MochiFitterボーン偏差がやや大きいため外観確認が必要です (pos={maxPosDelta:F3}m, rot={maxRotDelta:F1}deg)",
                    $"maxPos={maxPosDelta:F3};maxRot={maxRotDelta:F1}");
            }

            // Item 212: Visual QA (fgMin / clip and completeness) only ever
            // evaluates the four canonical angle images. Face close-ups and
            // expression captures live under separate result fields and are
            // filtered out even if a caller passes a combined list.
            var fourAnglePaths = KaihenExpressionPreset.SelectFourAnglePathsForQa(job.selection_id, previewPaths);
            if (previewStatus != "rendered" || fourAnglePaths.Length < 4 ||
                (qaMetrics.has_data && qaMetrics.min_foreground_ratio < 0.015f)) {
                AddCheck("preview_render_incomplete", "critical",
                    $"4アングルプレビューの描画が未完了または空白です (status={previewStatus}, count={fourAnglePaths.Length})",
                    $"fgMin={qaMetrics.min_foreground_ratio:F3}");
            } else if (qaMetrics.has_data && (qaMetrics.min_foreground_ratio < 0.06f || qaMetrics.max_border_clip_ratio > 0.03f)) {
                AddCheck("preview_framing_warning", "warning",
                    "プレビュー画像で被写体が小さすぎるか端で見切れている可能性があります",
                    $"fgMin={qaMetrics.min_foreground_ratio:F3};clip={qaMetrics.max_border_clip_ratio:F3}");
            }

            if (job.strip_base_clothing && attachedItems.Length > 0) {
                if (hasCombinedOutfitBounds && modBaseAppliedRemovals != null && modBaseAppliedRemovals.Length > 0 &&
                    anim != null && anim.isHuman) {
                    var hipsTr = anim.GetBoneTransform(HumanBodyBones.Hips);
                    var chestTr = anim.GetBoneTransform(HumanBodyBones.UpperChest) ?? anim.GetBoneTransform(HumanBodyBones.Chest);
                    if (hipsTr != null && chestTr != null) {
                        var torsoSpan = chestTr.position.y - hipsTr.position.y;
                        if (torsoSpan > 0.05f &&
                            (combinedOutfitBounds.min.y > hipsTr.position.y + torsoSpan * 0.35f ||
                             combinedOutfitBounds.max.y < chestTr.position.y)) {
                            AddCheck("partial_outfit_coverage_suspect", "warning",
                                "素体衣装を除去しましたが装着衣装が胴体または腰回りを十分に覆っていません（重ね着・外観確認推奨）",
                                $"minY={combinedOutfitBounds.min.y:F2};maxY={combinedOutfitBounds.max.y:F2};hipsY={hipsTr.position.y:F2};chestY={chestTr.position.y:F2}");
                        }
                    }
                }
                if (qaMetrics.modbase_diff_ratio >= 0f && qaMetrics.modbase_diff_ratio < 0.045f && maxOutfitHeight >= 0.25f) {
                    AddCheck("outfit_silhouette_minimal", "warning",
                        $"素体との見た目差分が極端に小さいため衣装の埋まり・非表示が疑われます (diff={qaMetrics.modbase_diff_ratio:P1})",
                        $"diff={qaMetrics.modbase_diff_ratio:F4}");
                }

                // Flag suspected chest/hip enlargement or unconfigured shrink when torso-covering outfit lacks any shrink/cutter handling.
                var hasEnlargedChestOnBody = false;
                var torsoShrinkNames = new List<string>();
                var anyTorsoShrinkActive = false;
                foreach (var r in activeRenderers) {
                    if (IsUnderAnyAttached(r.transform, attachedItems) || !(r is SkinnedMeshRenderer bSmr) || bSmr.sharedMesh == null) continue;
                    var mesh = bSmr.sharedMesh;
                    for (var bi = 0; bi < mesh.blendShapeCount; bi++) {
                        var bname = mesh.GetBlendShapeName(bi) ?? "";
                        var weight = bSmr.GetBlendShapeWeight(bi);
                        if ((bname.IndexOf("Breasts_Big", StringComparison.OrdinalIgnoreCase) >= 0 ||
                             bname.IndexOf("Breasts_Cow", StringComparison.OrdinalIgnoreCase) >= 0) &&
                            weight > 5f) {
                            hasEnlargedChestOnBody = true;
                        }
                        if (bname.IndexOf("Shrink_", StringComparison.OrdinalIgnoreCase) >= 0 &&
                            (bname.IndexOf("Cloth", StringComparison.OrdinalIgnoreCase) >= 0 ||
                             bname.IndexOf("Body", StringComparison.OrdinalIgnoreCase) >= 0 ||
                             bname.IndexOf("Torso", StringComparison.OrdinalIgnoreCase) >= 0 ||
                             bname.IndexOf("Chest", StringComparison.OrdinalIgnoreCase) >= 0 ||
                             bname.IndexOf("Bust", StringComparison.OrdinalIgnoreCase) >= 0 ||
                             bname.IndexOf("Breast", StringComparison.OrdinalIgnoreCase) >= 0 ||
                             bname.IndexOf("Upper", StringComparison.OrdinalIgnoreCase) >= 0 ||
                             bname.IndexOf("Top", StringComparison.OrdinalIgnoreCase) >= 0)) {
                            torsoShrinkNames.Add(bname);
                            if (weight > 5f) anyTorsoShrinkActive = true;
                        }
                    }
                }
                var anyMochiTorso = false;
                for (var i = 0; i < attachedItems.Length; i++) {
                    var it = attachedItems[i];
                    if (it == null) continue;
                    var mode = FitSpecForItem(job, i).fit_mode;
                    if (!string.Equals(mode, "mochifitter", StringComparison.OrdinalIgnoreCase) &&
                        !string.Equals(job.fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase)) continue;
                    if (ComputeVisibleAvatarBounds(instance, requireActive: true, r => r.transform.IsChildOf(it.transform), out var mOb) &&
                        mOb.size.y >= 0.35f) {
                        anyMochiTorso = true;
                        break;
                    }
                }
                if ((hasEnlargedChestOnBody && maxOutfitHeight >= 0.25f) ||
                    (anyMochiTorso && torsoShrinkNames.Count > 0 && !anyTorsoShrinkActive)) {
                    var hasOutfitBigOrShrink = attachedItems.Any(it => it != null && it.GetComponentsInChildren<MonoBehaviour>(true).Any(c =>
                        c != null && (c.GetType().Name == "ModularAvatarShapeChanger" || c.GetType().Name == "ModularAvatarMeshCutter" ||
                                      c.GetType().Name == "ModularAvatarBlendshapeSync")));
                    if (!hasOutfitBigOrShrink) {
                        var summary = hasEnlargedChestOnBody
                            ? "素体の胸囲シェイプキーが有効のまま胴体衣装にShrink/MeshCutter設定がなく貫通の恐れがあります"
                            : $"MochiFitter変換衣装に対して素体のShrink系シェイプキー({torsoShrinkNames[0]})が未設定のため貫通の恐れがあります（外観要確認）";
                        var metric = hasEnlargedChestOnBody
                            ? "breastsBigActive=true"
                            : $"unconfiguredShrink={torsoShrinkNames[0]}";
                        AddCheck("shrink_shape_unconfigured_suspect", "warning", summary, metric);
                    }
                }
            }

            foreach (var err in validationErrors) {
                if (!checks.Any(c => c.severity == "critical" && c.summary == err)) {
                    checks.Add(new VisualQaCheck { code = "validation_error", severity = "critical", summary = err, metric = "" });
                }
            }

            modBaseRemainingActive = remainingBaseList.ToArray();
            qaChecks = checks.ToArray();
            if (hasCritical) {
                qaStatus = "failed";
                qaSummary = checks.First(c => c.severity == "critical").summary;
            } else if (hasWarning) {
                qaStatus = "review_required";
                qaSummary = checks.First(c => c.severity == "warning").summary;
            } else {
                qaStatus = "passed";
                qaSummary = qaMetrics.modbase_diff_ratio >= 0f
                    ? $"0-token視覚QA合格 (4アングル描画完了・素体衣服除去{modBaseAppliedRemovals.Length}件・差分{qaMetrics.modbase_diff_ratio:P0})"
                    : $"0-token視覚QA合格 (4アングル描画完了・素体除去{modBaseAppliedRemovals.Length}件)";
                checks.Add(new VisualQaCheck { code = "visual_qa_passed", severity = "info", summary = qaSummary, metric = $"fgMin={qaMetrics.min_foreground_ratio:F3}" });
                qaChecks = checks.ToArray();
            }
        }

        static string DeriveMochiFitterResultField(
            string topLevel, ItemFitResult[] itemFitResults, Func<ItemFitResult, string> selector) {
            if (!string.IsNullOrWhiteSpace(topLevel)) return topLevel;
            if (itemFitResults == null || itemFitResults.Length == 0) return "";
            var vals = itemFitResults
                .Where(r => r != null && string.Equals(r.fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase))
                .Select(r => (selector(r) ?? "").Trim())
                .Where(s => !string.IsNullOrEmpty(s))
                .Distinct(StringComparer.Ordinal)
                .ToArray();
            return vals.Length > 0 ? string.Join(", ", vals) : "";
        }

        static void FinalizeAvatarVariant(
            Job job, string data, GameObject avatar, GameObject[] items, List<string> createdAssets,
            string stage1Config, string stage2Config, string[] convertedPaths, string[] convertedGuids,
            ItemFitResult[] itemFitResults = null) {
            var projectRoot = Directory.GetParent(Application.dataPath).FullName;
            var outputName = OutputName(job);
            var output = KaihenNaming.PrefabPathForOutputName(outputName);
            var cau = SettingDirectory + "/" + job.selection_id + ".asset";
            EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
            var instance = (GameObject)PrefabUtility.InstantiatePrefab(avatar);
            var savedOk = false;
            var warnings = new List<string>();
            var validationErrors = new List<string>();
            var cowMaterials = new Dictionary<Material, Material>();
            var modBaseAppliedRemovals = new List<string>();
            try {
                instance.name = outputName;
                var manager = Components(instance, PipelineType).Single();
                var serialized = new SerializedObject(manager);
                var blueprint = serialized.FindProperty("blueprintId");
                if (blueprint == null) throw new InvalidOperationException("Blueprint field missing");
                blueprint.stringValue = job.blueprint_id ?? "";
                serialized.ApplyModifiedPropertiesWithoutUndo();
                PrefabUtility.RecordPrefabInstancePropertyModifications(manager);
                ApplyModBaseRemoveObjects(instance, job.mod_base_remove_objects, modBaseAppliedRemovals);
                if (job.strip_base_clothing && items.Length > 0 &&
                    (job.mod_base_remove_objects == null || job.mod_base_remove_objects.Length == 0) &&
                    (job.mod_base_keep_objects == null || job.mod_base_keep_objects.Length == 0)) {
                    var fallbackCloth = instance.GetComponentsInChildren<Renderer>(true)
                        .Where(r => IsRenderableMesh(r, requireActive: true))
                        .Select(r => NormalizeNodePath(r.transform, instance.transform))
                        .Where(p => IsLikelyClothingRenderer(p, p.Split('/').LastOrDefault() ?? p))
                        .Distinct(StringComparer.Ordinal)
                        .ToArray();
                    ApplyModBaseRemoveObjects(instance, fallbackCloth, modBaseAppliedRemovals);
                }
                ApplyRemoveObjects(instance, job.remove_objects);
                var attachedOutfits = new List<GameObject>(items.Length);
                var attachedRelPaths = new List<string>(items.Length);
                var sourceItemHasMesh = new bool[items.Length];
                for (var itemIdx = 0; itemIdx < items.Length; itemIdx++) {
                    var item = items[itemIdx];
                    sourceItemHasMesh[itemIdx] = item != null &&
                        item.GetComponentsInChildren<Renderer>(true).Any(r => IsRenderableMesh(r, requireActive: false));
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
                    var rel = AnimationUtility.CalculateTransformPath(outfit.transform, instance.transform);
                    if (!string.IsNullOrEmpty(rel)) attachedRelPaths.Add(rel);
                }
                var scaleSummary = ApplyScaleCompensation(instance, attachedOutfits, warnings);
                var autoCombinationAdjustments = new List<string>();
                if (job.auto_combination_adjustments != null) {
                    autoCombinationAdjustments.AddRange(
                        job.auto_combination_adjustments.Where(s => !string.IsNullOrWhiteSpace(s)));
                }
                var preservedAlignedBodyShapes = new HashSet<string>(StringComparer.Ordinal);
                for (var i = 0; i < attachedOutfits.Count; i++) {
                    var spec = FitSpecForItem(job, i);
                    var isMochiFitter = string.Equals(spec.fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase);
                    SyncCompatibleNativeBodyBlendshapes(
                        instance, attachedOutfits[i], attachedOutfits, job.overrides, warnings, autoCombinationAdjustments,
                        isMochiFitter, preservedAlignedBodyShapes);
                }
                ApplyOverrides(instance, job, cowMaterials, createdAssets, attachedOutfits);
                KaihenBlendshape.FinalizeOutfitBlendshapes(
                    instance, attachedOutfits,
                    (smr, shape) => IsExplicitBlendShapeOverride(job.overrides, smr, instance, shape),
                    autoCombinationAdjustments, warnings);
                RepairMaterialsOnInstance(instance, job, cowMaterials, createdAssets, warnings);
                ApplyStandardAdjustments(instance, job);
                var faceEmoSetup = EnsureFaceEmoSetup(instance, job.selection_id, createdAssets);
                if (faceEmoSetup != null && faceEmoSetup.Warnings != null)
                    warnings.AddRange(faceEmoSetup.Warnings);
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
                // Track the saved Variant immediately so every failure below
                // rolls it back before its generated Face Emo dependencies.
                createdAssets.Add(output);
                // Item 234: align the selection-owned Face Emo project asset (auto-created
                // or copied from an existing setup) with the saved Variant root name used
                // by FaceEmoBackupper.RestorePath. User/source Face Emo assets are never
                // modified here.
                if (faceEmoSetup != null && faceEmoSetup.Setting != null) {
                    var savedRootName = string.IsNullOrEmpty(saved.name)
                        ? Path.GetFileNameWithoutExtension(output)
                        : saved.name;
                    faceEmoSetup.Setting.TargetAvatarPath = "/" + savedRootName;
                    EditorUtility.SetDirty(faceEmoSetup.Setting);
                    if (faceEmoSetup.Project != null) EditorUtility.SetDirty(faceEmoSetup.Project);
                }
                AssetDatabase.SaveAssets();

                RenderMultiAnglePreviews(
                    saved, job.selection_id, projectRoot, attachedRelPaths.ToArray(),
                    out var previewPaths, out var previewStatus, out var previewReason, out var qaMetrics);
                // Item 212: face close-up and expression preset captures are
                // captured separately from the temporary clone. Their paths are
                // never passed to EvaluateVisualQuality or the 4-angle fgMin/clip
                // metrics, so appearance-OK gating keeps using only 4 angles.
                var expressionCapture = RenderExpressionPreviews(saved, faceEmoSetup, job.selection_id, projectRoot);
                if (expressionCapture.status != "rendered" && !string.IsNullOrWhiteSpace(expressionCapture.reason))
                    warnings.Add("表情プレビュー: " + expressionCapture.reason);

                EvaluateVisualQuality(
                    instance, job, attachedOutfits.ToArray(), sourceItemHasMesh,
                    modBaseAppliedRemovals.ToArray(), qaMetrics, previewStatus, previewPaths,
                    maxPosDelta, maxRotDelta, warnings, validationErrors,
                    out var qaStatus, out var qaSummary, out var qaChecks, out var modBaseRemaining);

                var requestedVis = string.IsNullOrWhiteSpace(job.visibility)
                    ? (string.IsNullOrEmpty(job.blueprint_id) ? "private" : "preserve")
                    : job.visibility.Trim().ToLowerInvariant();
                var visNote = requestedVis == "public"
                    ? "Public upload requested (CAU 0.3.12 defaults new uploads to Private; confirm visibility in VRCSDK Control Panel/VRChat after upload)."
                    : (requestedVis == "preserve"
                        ? "Preserve existing avatar visibility on VRChat during update."
                        : "Private upload setting requested.");

                var resultSourceCharacter = DeriveMochiFitterResultField(job.source_character, itemFitResults, r => r.source_character);
                var resultTargetCharacter = DeriveMochiFitterResultField(job.target_character, itemFitResults, r => r.target_character);
                var resultProfileId = DeriveMochiFitterResultField(job.profile_id, itemFitResults, r => r.profile_id);

                Result MakeResult(string state, string uploadSettingId, string outputPrefabGuid, string outputPrefabPath,
                    string outputSha, string outputMetaSha, string settingSha, string settingMetaSha,
                    DependencyFile[] deps, string[] errors) {
                    return new Result {
                        selection_id = job.selection_id, request_hash = job.request_hash,
                        attempt_id = job.attempt_id, output_name = outputName,
                        output_prefab_guid = outputPrefabGuid, output_prefab_path = outputPrefabPath,
                        requested_blueprint_id = job.blueprint_id, platforms = job.platforms,
                        requested_visibility = requestedVis, visibility_note = visNote,
                        upload_setting_id = uploadSettingId, state = state,
                        fit_mode = string.IsNullOrWhiteSpace(job.fit_mode) ? "native" : job.fit_mode,
                        source_character = resultSourceCharacter, target_character = resultTargetCharacter,
                        profile_id = resultProfileId,
                        mochifitter_stage1_config = stage1Config, mochifitter_stage2_config = stage2Config,
                        converted_outfit_prefab_paths = convertedPaths.Where(s => !string.IsNullOrEmpty(s)).ToArray(),
                        converted_outfit_prefab_guids = convertedGuids.Where(s => !string.IsNullOrEmpty(s)).ToArray(),
                        item_fit_results = itemFitResults ?? Array.Empty<ItemFitResult>(),
                        scale_compensation = scaleSummary,
                        retarget_max_pos_delta = maxPosDelta,
                        retarget_max_rot_delta = maxRotDelta,
                        sdk_autofix_applied = sdkAutofix,
                        preview_status = previewStatus,
                        preview_reason = previewReason,
                        preview_paths = previewPaths,
                        face_preview_path = expressionCapture.face_preview_path ?? "",
                        expression_status = expressionCapture.status ?? "unavailable",
                        expression_reason = expressionCapture.reason ?? "",
                        expression_skipped_reasons = expressionCapture.skipped_reasons ?? Array.Empty<string>(),
                        expression_presets = expressionCapture.presets ?? Array.Empty<ExpressionPresetResult>(),
                        visual_qa_status = qaStatus,
                        visual_qa_summary = qaSummary,
                        visual_qa_checks = qaChecks,
                        mod_base_applied_removals = modBaseAppliedRemovals.ToArray(),
                        mod_base_remaining_active = modBaseRemaining,
                        combination_rule_hits = job.combination_rule_hits ?? Array.Empty<string>(),
                        auto_combination_adjustments = autoCombinationAdjustments.Distinct(StringComparer.Ordinal).ToArray(),
                        validation_warnings = warnings.ToArray(),
                        validation_errors = errors,
                        dependencies = deps,
                        output_sha256 = outputSha, output_meta_sha256 = outputMetaSha,
                        setting_sha256 = settingSha, setting_meta_sha256 = settingMetaSha,
                    };
                }

                if (qaStatus == "failed") {
                    var failResult = MakeResult(
                        "visual_qa_failed", "", "", "",
                        "", "", "", "",
                        Array.Empty<DependencyFile>(),
                        validationErrors.Concat(new[] { qaSummary }).Distinct().ToArray());
                    WriteReceipt(Path.Combine(data, "batch-result.json"), failResult);
                    throw new InvalidOperationException("Visual QA failed: " + qaSummary);
                }

                // Face Emo precheck runs on the actually saved variant and generated
                // FaceEmoProject/ExMenu/FX before CAU registration and before any
                // upload-ready receipt exists. A provisional receipt is checked by
                // the same qa.* rules as --result-json and overwritten on completion.
                var precheckReceipt = MakeResult(
                    "faceemo_precheck_pending", "", AssetDatabase.AssetPathToGUID(output), output,
                    FileSha256(output), File.Exists(output + ".meta") ? FileSha256(output + ".meta") : "", "", "",
                    Array.Empty<DependencyFile>(), validationErrors.ToArray());
                WriteReceipt(Path.Combine(data, "batch-result.json"), precheckReceipt);
                var precheck = KaihenFaceEmoPrecheck.Check(new FaceEmoPrecheckOptions {
                    ProjectRoot = projectRoot,
                    AvatarPrefab = output,
                    SelectionId = job.selection_id,
                    ResultJson = Path.Combine(data, "batch-result.json"),
                    // Item 234/235 integration extensions (kit default flags stay off).
                    ValidateTargetAvatarPath = true,
                    DistinguishDefaultShell = true,
                });
                string precheckPassSummary = "";
                if (precheck.ExitCode != 0) {
                    var failChecks = precheck.Findings
                        .Where(f => f.Level == "FAIL")
                        .Select(f => new FaceEmoPrecheckCheck {
                            code = f.Check,
                            severity = "critical",
                            summary = KaihenFaceEmoPrecheck.JapaneseGuidance(f) + ": " + f.Detail,
                            path = f.File,
                            field = f.Field,
                        }).ToArray();
                    if (failChecks.Length == 0) {
                        failChecks = new[] { new FaceEmoPrecheckCheck {
                            code = "faceemo.precheck.execution",
                            severity = "critical",
                            summary = "Face Emo事前チェックを実行できません: " + (precheck.Error ?? ""),
                            path = output,
                            field = "",
                        } };
                    }
                    var details = failChecks.Select(c =>
                        c.summary + (string.IsNullOrEmpty(c.path) ? "" : " [" + c.path + (string.IsNullOrEmpty(c.field) ? "" : ":" + c.field) + "]"));
                    var failSummary = "Face Emo事前チェック不合格 (" + failChecks.Length + "件): " + string.Join(" / ", details);
                    precheckReceipt.state = "faceemo_precheck_failed";
                    precheckReceipt.faceemo_precheck_status = "failed";
                    precheckReceipt.faceemo_precheck_summary = failSummary;
                    precheckReceipt.faceemo_precheck_checks = failChecks;
                    WriteReceipt(Path.Combine(data, "batch-result.json"), precheckReceipt);
                    throw new InvalidOperationException("FaceEmo precheck failed: " + failSummary);
                }

                // Issue #42: strip FaceEmo editor-only components only after
                // RenderExpressionPreviews and FaceEmoPrecheck have finished reading
                // MenuRepositoryComponent / FaceEmoLauncherComponent, then re-save
                // the variant prefab while preserving FaceEmoProject.asset,
                // FaceEmoPrefab, and generated FX expression layers.
                if (StripFaceEmoEditorComponents(instance, warnings) > 0) {
                    saved = PrefabUtility.SaveAsPrefabAsset(instance, output, out bool stripSaveSuccess);
                    if (!stripSaveSuccess || saved == null || PrefabUtility.GetPrefabAssetType(saved) != PrefabAssetType.Variant)
                        throw new InvalidOperationException("Variant re-save after FaceEmo editor component removal failed");
                    AssetDatabase.SaveAssets();
                }
                precheckPassSummary = "Face Emo事前チェック合格 (FAIL=0 / WARN=" + precheck.WarnCount + " / PASS=" + precheck.PassCount + ")";

                var setting = ScriptableObject.CreateInstance<AvatarUploadSetting>();
                setting.avatarName = outputName;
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

                var result = MakeResult(
                    "cau_registered", cau,
                    AssetDatabase.AssetPathToGUID(output), output,
                    FileSha256(output), File.Exists(output + ".meta") ? FileSha256(output + ".meta") : "",
                    FileSha256(cau), File.Exists(cau + ".meta") ? FileSha256(cau + ".meta") : "",
                    depSnapshot, validationErrors.ToArray());
                result.faceemo_precheck_status = "passed";
                result.faceemo_precheck_summary = precheckPassSummary;
                result.faceemo_precheck_checks = Array.Empty<FaceEmoPrecheckCheck>();
                WriteReceipt(Path.Combine(data, "batch-result.json"), result);
            } finally {
                if (!savedOk) {
                    RollbackCreatedAssets(createdAssets);
                }
                UnityEngine.Object.DestroyImmediate(instance);
            }
        }

        static ItemFitSpec FitSpecForItem(Job job, int idx) {
            if (job.item_fits != null && job.item_fits.Length > 0) {
                var explicitSpec = job.item_fits.FirstOrDefault(f => f != null && f.item_index == idx);
                if (explicitSpec != null) {
                    return new ItemFitSpec {
                        item_index = idx,
                        fit_mode = string.IsNullOrWhiteSpace(explicitSpec.fit_mode) ? "native" : explicitSpec.fit_mode.Trim().ToLowerInvariant(),
                        source_character = (explicitSpec.source_character ?? "").Trim(),
                        target_character = (explicitSpec.target_character ?? "").Trim(),
                        profile_id = (explicitSpec.profile_id ?? "").Trim(),
                        expected_stage1_config = (explicitSpec.expected_stage1_config ?? "").Trim(),
                        expected_stage2_config = (explicitSpec.expected_stage2_config ?? "").Trim(),
                    };
                }
            }
            return new ItemFitSpec {
                item_index = idx,
                fit_mode = string.IsNullOrWhiteSpace(job.fit_mode) ? "native" : job.fit_mode.Trim().ToLowerInvariant(),
                source_character = job.source_character ?? "",
                target_character = job.target_character ?? "",
                profile_id = job.profile_id ?? "",
                expected_stage1_config = "",
                expected_stage2_config = "",
            };
        }

        static bool ConfigMatchesExpected(string actualPath, string expectedPath) {
            if (string.IsNullOrWhiteSpace(expectedPath)) return true;
            if (string.IsNullOrWhiteSpace(actualPath)) return false;
            var a = actualPath.Replace('\\', '/').Trim();
            var e = expectedPath.Replace('\\', '/').Trim();
            if (string.Equals(a, e, StringComparison.OrdinalIgnoreCase)) return true;
            return string.Equals(Path.GetFileName(a), Path.GetFileName(e), StringComparison.OrdinalIgnoreCase);
        }

        static void RunMochiFitterSequence(
            Job job, string data, GameObject avatar, GameObject[] sourceItems, int idx,
            GameObject[] convertedItems, string[] convertedPaths, string[] convertedGuids,
            ItemFitResult[] itemFitResults,
            List<string> createdAssets, string stage1Cfg, string stage2Cfg) {
            if (idx >= sourceItems.Length) {
                FinalizeAvatarVariant(job, data, avatar, convertedItems, createdAssets,
                    stage1Cfg, stage2Cfg, convertedPaths, convertedGuids, itemFitResults);
                if (Application.isBatchMode) EditorApplication.Exit(0);
                return;
            }
            var itemFit = FitSpecForItem(job, idx);
            if (!string.Equals(itemFit.fit_mode, "mochifitter", StringComparison.OrdinalIgnoreCase)) {
                convertedItems[idx] = sourceItems[idx];
                convertedPaths[idx] = "";
                convertedGuids[idx] = "";
                itemFitResults[idx] = new ItemFitResult {
                    item_index = idx,
                    fit_mode = "native",
                    source_character = "",
                    target_character = "",
                    profile_id = "",
                    stage1_config = "",
                    stage2_config = "",
                    converted_prefab_path = "",
                    converted_prefab_guid = "",
                };
                RunMochiFitterSequence(job, data, avatar, sourceItems, idx + 1,
                    convertedItems, convertedPaths, convertedGuids, itemFitResults, createdAssets, stage1Cfg, stage2Cfg);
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
                var folderName = sourceItems.Length == 1 ? OutputName(job) : OutputName(job) + "_" + idx;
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
                var topMatches = new List<object>();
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
                    var rawStage1 = ReflectedValue(conv, "templateStage1Config") as string ?? "";
                    var rawStage2 = ReflectedValue(conv, "templateStage2Config") as string ?? ReflectedValue(conv, "configFilePath") as string ?? "";
                    if (!ConfigMatchesExpected(rawStage1, itemFit.expected_stage1_config) ||
                        !ConfigMatchesExpected(rawStage2, itemFit.expected_stage2_config)) {
                        continue;
                    }
                    var disp = (ReflectedValue(conv, "displayName") as string ?? "").ToLowerInvariant();
                    var cfg = rawStage2.ToLowerInvariant();
                    var isFc = cSrcRaw.ToLowerInvariant().Contains("_fc") || cDstRaw.ToLowerInvariant().Contains("_fc") ||
                               disp.Contains("_fc") || cfg.Contains("_fc");
                    if (!wantFc && isFc && !(srcExact && dstExact) &&
                        string.IsNullOrEmpty(itemFit.expected_stage1_config) &&
                        string.IsNullOrEmpty(itemFit.expected_stage2_config)) continue;
                    var score = (srcExact ? 100 : 10) + (dstExact ? 100 : 10) + (wantFc == isFc ? 20 : 0);
                    foreach (var tok in profTokens) {
                        if (disp.Contains(tok) || cfg.Contains(tok)) score += 40;
                    }
                    if (score > bestScore) {
                        bestScore = score;
                        topMatches.Clear();
                        topMatches.Add(conv);
                    } else if (score == bestScore) {
                        topMatches.Add(conv);
                    }
                }
                if (topMatches.Count == 0)
                    throw new InvalidOperationException(
                        $"Item #{idx + 1} ({itemFit.source_character} -> {itemFit.target_character}, profile={itemFit.profile_id}): MochiFitter変換設定を確定できません。MochiFitter公式ツールで手動適用・確認してください。");
                if (topMatches.Count > 1) {
                    var candDesc = string.Join(", ", topMatches.Select(c =>
                        (ReflectedValue(c, "displayName") as string ?? ReflectedValue(c, "sourceAvatarName") as string ?? "?") + " [" +
                        (ReflectedValue(c, "templateStage1Config") as string ?? "") + " -> " +
                        (ReflectedValue(c, "templateStage2Config") as string ?? ReflectedValue(c, "configFilePath") as string ?? "") + "]"));
                    throw new InvalidOperationException(
                        $"Item #{idx + 1} ({itemFit.source_character} -> {itemFit.target_character}) のMochiFitter変換候補が複数あり推測せず停止しました: {candDesc}。公式ツールで手動適用してください。");
                }
                var matchedConv = topMatches[0];

                var tgtName = (string)ReflectedValue(matchedConv, "targetAvatarName");
                var srcName = (string)ReflectedValue(matchedConv, "sourceAvatarName");
                var srcDisplay = ReflectedValue(matchedConv, "displayName") as string ?? srcName;
                var convStage1 = ReflectedValue(matchedConv, "templateStage1Config") as string ?? "";
                var convStage2 = ReflectedValue(matchedConv, "templateStage2Config") as string ?? ReflectedValue(matchedConv, "configFilePath") as string ?? "";
                itemFitResults[idx] = new ItemFitResult {
                    item_index = idx,
                    fit_mode = "mochifitter",
                    source_character = itemFit.source_character ?? "",
                    target_character = itemFit.target_character ?? "",
                    profile_id = itemFit.profile_id ?? "",
                    stage1_config = convStage1,
                    stage2_config = convStage2,
                    converted_prefab_path = "",
                    converted_prefab_guid = "",
                };
                if (!string.IsNullOrEmpty(convStage1)) {
                    stage1Cfg = string.IsNullOrEmpty(stage1Cfg) ? convStage1 : (stage1Cfg + " | " + convStage1);
                }
                if (!string.IsNullOrEmpty(convStage2)) {
                    stage2Cfg = string.IsNullOrEmpty(stage2Cfg) ? convStage2 : (stage2Cfg + " | " + convStage2);
                }

                var tgtList = (IList)ReflectedValue(window, "targetAvatarNames");
                var tgtMatches = new List<int>();
                for (var j = 0; j < tgtList.Count; j++) {
                    if (string.Equals(tgtList[j] as string, tgtName, StringComparison.Ordinal)) tgtMatches.Add(j);
                }
                if (tgtMatches.Count != 1) throw new InvalidOperationException($"Target character index must match uniquely ({tgtMatches.Count}): {tgtName}");
                var tgtIdx = tgtMatches[0];
                SetReflectedValue(window, "selectedTargetAvatarIndex", tgtIdx);
                SetReflectedValue(window, "selectedTargetAvatarName", tgtName);
                InvokeReflected(window, "UpdateSourceAvatarNames");

                var srcList = (IList)ReflectedValue(window, "sourceAvatarNamesForTarget");
                var exactSrcMatches = new List<int>();
                var normSrcMatches = new List<int>();
                var wantSrcNorm = NormalizeCharKey(srcName);
                for (var j = 0; j < srcList.Count; j++) {
                    var cand = srcList[j] as string;
                    if (string.Equals(cand, srcDisplay, StringComparison.Ordinal) ||
                        string.Equals(cand, srcName, StringComparison.Ordinal)) {
                        exactSrcMatches.Add(j);
                    } else if (!string.IsNullOrEmpty(wantSrcNorm) && NormalizeCharKey(cand) == wantSrcNorm) {
                        normSrcMatches.Add(j);
                    }
                }
                var resolvedSrcMatches = exactSrcMatches.Count > 0 ? exactSrcMatches : normSrcMatches;
                if (resolvedSrcMatches.Count != 1) {
                    var availSrc = string.Join(", ", srcList.Cast<object>().Select(x => x?.ToString() ?? ""));
                    throw new InvalidOperationException(
                        $"Source character index could not be uniquely matched ({resolvedSrcMatches.Count}): {srcDisplay} / {srcName} (available: {availSrc})");
                }
                var srcIdx = resolvedSrcMatches[0];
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
                    if (itemFitResults[idx] != null) {
                        itemFitResults[idx].converted_prefab_path = normalizedOutPath;
                        itemFitResults[idx].converted_prefab_guid = outGuid;
                    }
                    createdAssets.Add(normalizedOutPath);
                    RunMochiFitterSequence(job, data, avatar, sourceItems, idx + 1,
                        convertedItems, convertedPaths, convertedGuids, itemFitResults, createdAssets, stage1Cfg, stage2Cfg);
                } catch (Exception ex) {
                    EditorApplication.update -= poller;
                    Debug.LogException(ex);
                    RollbackCreatedAssets(createdAssets);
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
            var outputName = OutputName(job);
            var output = KaihenNaming.PrefabPathForOutputName(outputName);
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
                        new ItemFitResult[items.Length],
                        createdAssets, "", "");
                    return;
                } catch (Exception ex) {
                    Debug.LogException(ex);
                    if (Application.isBatchMode) EditorApplication.Exit(1);
                    throw;
                }
            }
            try {
                var nativeFitResults = Enumerable.Range(0, items.Length).Select(i => new ItemFitResult {
                    item_index = i,
                    fit_mode = "native",
                    source_character = "",
                    target_character = "",
                    profile_id = "",
                    stage1_config = "",
                    stage2_config = "",
                    converted_prefab_path = "",
                    converted_prefab_guid = "",
                }).ToArray();
                FinalizeAvatarVariant(job, data, avatar, items, createdAssets, "", "", Array.Empty<string>(), Array.Empty<string>(), nativeFitResults);
            } catch (Exception ex) {
                Debug.LogException(ex);
                if (Application.isBatchMode) {
                    EditorApplication.Exit(1);
                    return;
                }
                throw;
            }
        }
    }
}
