using System;
using UnityEngine;
using UnityEngine.SceneManagement;
using UnityEditor;
using UnityEditor.SceneManagement;
using Suzuryg.FaceEmo.Components;
using Suzuryg.FaceEmo.Components.Data;

namespace KaihenFactory {
    // FaceEmo stores launcher/menu state as scene objects. KaihenFactory keeps the
    // editable state in a project asset (so it survives Prefab Variant saves) and
    // binds each loaded scene/prefab-stage instance to its own avatar descriptor.
    [InitializeOnLoad]
    public static class KaihenFaceEmoBinding {
        const string DescriptorType = "VRC.SDK3.Avatars.Components.VRCAvatarDescriptor";
        static bool scheduled;

        static KaihenFaceEmoBinding() {
            EditorApplication.delayCall += Schedule;
            EditorApplication.hierarchyChanged += Schedule;
            PrefabStage.prefabStageOpened += _ => Schedule();
        }

        static void Schedule() {
            if (Application.isBatchMode || scheduled) return;
            scheduled = true;
            EditorApplication.delayCall += RunScheduled;
        }

        static void RunScheduled() {
            scheduled = false;
            BindAllNow();
        }

        static T Clone<T>(T source) where T : ScriptableObject {
            if (source == null) return null;
            var copy = ScriptableObject.CreateInstance<T>();
            EditorUtility.CopySerialized(source, copy);
            copy.name = source.name;
            copy.hideFlags = HideFlags.None;
            return copy;
        }

        static T CloneIfPersistent<T>(T source) where T : ScriptableObject =>
            source != null && EditorUtility.IsPersistent(source) ? Clone(source) : source;

        static MonoBehaviour FindAvatarDescriptor(Component component) {
            for (var t = component == null ? null : component.transform; t != null; t = t.parent) {
                foreach (var mb in t.GetComponents<MonoBehaviour>()) {
                    if (mb != null && mb.GetType().FullName == DescriptorType) return mb;
                }
            }
            return null;
        }

        static string ScenePath(Transform transform) {
            var parts = new System.Collections.Generic.Stack<string>();
            for (var t = transform; t != null; t = t.parent) parts.Push(t.name);
            return "/" + string.Join("/", parts);
        }

        static void BindOne(FaceEmoLauncherComponent launcher) {
            if (launcher == null || launcher.AV3Setting == null) return;
            if (!launcher.gameObject.scene.IsValid()) return;
            var stage = PrefabStageUtility.GetCurrentPrefabStage();
            var inPrefabStage = stage != null && launcher.gameObject.scene == stage.scene;
            if (EditorUtility.IsPersistent(launcher.gameObject) && !inPrefabStage) return;

            var existing = launcher.AV3Setting.TargetAvatar;
            if (existing != null && !EditorUtility.IsPersistent(existing) &&
                existing.gameObject.scene == launcher.gameObject.scene)
                return;

            var descriptor = FindAvatarDescriptor(launcher);
            if (descriptor == null) return;

            // A Prefab Stage must keep references to the selection-owned project
            // assets: saving a stage that points at transient clones serializes
            // null object references into the Variant. Bind the stage's descriptor
            // and path in memory while leaving persistent references attached.
            if (!inPrefabStage) {
                launcher.AV3Setting = CloneIfPersistent(launcher.AV3Setting);
                launcher.ThumbnailSetting = CloneIfPersistent(launcher.ThumbnailSetting);
                launcher.ExpressionEditorSetting = CloneIfPersistent(launcher.ExpressionEditorSetting);
                launcher.HierarchyViewState = CloneIfPersistent(launcher.HierarchyViewState);
                launcher.MenuItemListViewState = CloneIfPersistent(launcher.MenuItemListViewState);
                launcher.ViewSelection = CloneIfPersistent(launcher.ViewSelection);
                launcher.InspectorViewState = CloneIfPersistent(launcher.InspectorViewState);
            }
            if (launcher.AV3Setting == null) return;

            var repo = launcher.GetComponent<MenuRepositoryComponent>();
            if (!inPrefabStage && repo != null && repo.SerializableMenu != null && EditorUtility.IsPersistent(repo.SerializableMenu)) {
                var sourceMenu = repo.SerializableMenu;
                var menuCopy = Clone(sourceMenu);
                menuCopy.Registered = Clone(sourceMenu.Registered);
                menuCopy.Unregistered = Clone(sourceMenu.Unregistered);
                repo.SerializableMenu = menuCopy;
            }

            launcher.AV3Setting.TargetAvatar = descriptor;
            launcher.AV3Setting.TargetAvatarPath = ScenePath(descriptor.transform);
            launcher.InstanceId = launcher.gameObject.GetInstanceID();
            var checkpoint = launcher.GetComponent<RestorationCheckpoint>();
            if (checkpoint != null &&
                (checkpoint.TargetAvatar == null || EditorUtility.IsPersistent(checkpoint.TargetAvatar)))
                checkpoint.TargetAvatar = descriptor;
        }

        public static void BindAllNow() {
            foreach (var launcher in Resources.FindObjectsOfTypeAll<FaceEmoLauncherComponent>()) {
                try {
                    BindOne(launcher);
                } catch (Exception ex) {
                    Debug.LogWarning("KaihenFactory: FaceEmo binding skipped: " + ex.Message);
                }
            }
        }
    }
}
