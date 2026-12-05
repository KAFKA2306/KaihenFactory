using System;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;
using Anatawa12.ContinuousAvatarUploader.Editor;

namespace KaihenFactory {
    public static class Batch {
        [Serializable] public class Job {
            public string selection_id, request_hash, avatar_name, avatar_prefab_guid, batch_id;
            public string[] item_guids;
        }
        [Serializable] public class Result {
            public string selection_id, request_hash, output_prefab_guid, output_prefab_path, upload_setting_id, upload_group_path, state;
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
            public int schema_version = 1;
            public string event_id, event_type = "upload", selection_id, request_hash,
                output_prefab_guid, prefab_sha256, upload_setting_id, platform = "windows",
                upload_result = "success", blueprint_id, occurred_at, source = "manual_content_manager";
        }
        [MenuItem("Assets/KaihenFactory/Record confirmed Windows upload", true)]
        static bool CanRecordUpload() => Selection.activeObject is AvatarUploadSetting;

        [MenuItem("Assets/KaihenFactory/Record confirmed Windows upload")]
        static void RecordUpload() {
            try {
                var setting = Selection.activeObject as AvatarUploadSetting;
                var settingPath = AssetDatabase.GetAssetPath(setting);
                var id = Path.GetFileNameWithoutExtension(settingPath);
                if (setting == null || !setting.windows.enabled || !Guid.TryParseExact(id, "D", out _) ||
                    settingPath != "Assets/Uploader/KaihenFactory/" + id + ".asset")
                    throw new InvalidOperationException("Choose a generated Windows CAU setting");
                var root = Directory.GetParent(Application.dataPath).FullName;
                var local = Path.Combine(root, ".kaihenfactory");
                var dir = Path.Combine(local, "events");
                foreach (var p in new[] { local, dir, Path.Combine(local, "results") })
                    if (Directory.Exists(p) && (File.GetAttributes(p) & FileAttributes.ReparsePoint) != 0)
                        throw new InvalidOperationException("Link in history path");
                var result = JsonUtility.FromJson<Result>(File.ReadAllText(Path.Combine(local, "results", id + ".json")));
                var path = "Assets/KaihenFactory/Prefabs/" + id + ".prefab";
                var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(path);
                if (result == null || prefab == null || result.selection_id != id || result.state != "cau_registered" ||
                    result.upload_setting_id != settingPath || result.output_prefab_path != path ||
                    result.output_prefab_guid != AssetDatabase.AssetPathToGUID(path) ||
                    setting.avatarDescriptor == null ||
                    setting.avatarDescriptor.TryResolve() != Components(prefab, "VRC.SDK3.Avatars.Components.VRCAvatarDescriptor").Single())
                    throw new InvalidOperationException("CAU setting and saved output do not match");
                var pipeline = Components(prefab, "VRC.Core.PipelineManager").Single();
                if (EditorUtility.IsDirty(prefab) || EditorUtility.IsDirty(pipeline) || EditorUtility.IsDirty(setting))
                    throw new InvalidOperationException("Save the prefab and setting first");
                var blueprint = new SerializedObject(pipeline).FindProperty("blueprintId")?.stringValue;
                if (blueprint == null || !blueprint.StartsWith("avtr_", StringComparison.Ordinal) ||
                    !Guid.TryParseExact(blueprint.Substring(5), "D", out _))
                    throw new InvalidOperationException("No saved avatar Blueprint ID");
                string hash;
                using (var sha = System.Security.Cryptography.SHA256.Create())
                using (var stream = File.OpenRead(Path.Combine(root, path)))
                    hash = BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant();
                if (!EditorUtility.DisplayDialog("Record confirmed upload",
                    "Have you verified this exact avatar and current Windows upload in VRChat Content Manager? This records your confirmation, not an SDK notification.",
                    "Record confirmation", "Cancel")) return;
                var evt = new UploadEvent {
                    event_id = Guid.NewGuid().ToString(), selection_id = id, request_hash = result.request_hash,
                    output_prefab_guid = result.output_prefab_guid, prefab_sha256 = hash,
                    upload_setting_id = settingPath, blueprint_id = blueprint, occurred_at = DateTime.UtcNow.ToString("O")
                };
                Directory.CreateDirectory(dir);
                var dest = Path.Combine(dir, evt.event_id + ".json");
                File.WriteAllText(dest + ".tmp", JsonUtility.ToJson(evt, true));
                File.Move(dest + ".tmp", dest);
                EditorUtility.DisplayDialog("KaihenFactory", "Local confirmation recorded.", "OK");
            } catch (Exception ex) {
                EditorUtility.DisplayDialog("KaihenFactory", ex.Message, "OK");
            }
        }

        public static void Run() {
            var data = Path.Combine(Directory.GetParent(Application.dataPath).FullName, "Library/KaihenFactory");
            var job = JsonUtility.FromJson<Job>(File.ReadAllText(Path.Combine(data, "upload-request.json")));
            if (!Guid.TryParseExact(job.selection_id, "D", out _) || !Guid.TryParseExact(job.batch_id, "D", out _) || job.item_guids == null || job.item_guids.Length == 0 ||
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
            var groupPath = "Assets/Uploader/KaihenFactory/Batches/" + job.batch_id + ".asset";
            var group = AssetDatabase.LoadAssetAtPath<AvatarUploadSettingGroup>(groupPath);
            if (group == null && (File.Exists(groupPath) || File.Exists(groupPath + ".meta") || AssetDatabase.LoadMainAssetAtPath(groupPath) != null))
                throw new InvalidOperationException("CAU group path conflict");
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
                }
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
                Folder("Assets/Uploader/KaihenFactory/Batches");
                if (group == null) {
                    group = ScriptableObject.CreateInstance<AvatarUploadSettingGroup>();
                    group.avatars = new[] { setting };
                    AssetDatabase.CreateAsset(group, groupPath);
                } else {
                    group.avatars = group.avatars.Append(setting).ToArray();
                    EditorUtility.SetDirty(group);
                }
                AssetDatabase.SaveAssets();
                var result = new Result { selection_id = job.selection_id, request_hash = job.request_hash,
                    output_prefab_guid = AssetDatabase.AssetPathToGUID(output), output_prefab_path = output,
                    upload_setting_id = cau, upload_group_path = groupPath, state = "cau_registered" };
                var target = Path.Combine(data, "batch-result.json");
                File.WriteAllText(target + ".tmp", JsonUtility.ToJson(result, true));
                File.Move(target + ".tmp", target);
            } finally { UnityEngine.Object.DestroyImmediate(instance); }
        }
    }
}
