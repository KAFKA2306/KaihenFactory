using System;
using System.Collections.Generic;
using System.Linq;

namespace KaihenFactory {
    // Pure selection boundary shared with Batch.SelectPendingUploads. It has no
    // Unity dependencies, so the fail-closed selection rules can be unit tested
    // without invoking Unity or starting an upload.
    [Serializable]
    public sealed class ReviewSelectionTarget {
        public string selection_id, upload_setting_id, output_prefab_guid, avatar_name, visibility;
        public string[] platforms;
    }

    [Serializable]
    public sealed class ReviewSelectionManifest {
        public int schema_version;
        public string catalog_sha256;
        public string[] selection_ids;
        public ReviewSelectionTarget[] targets;
    }

    [Serializable]
    public sealed class ReviewCatalogRow {
        public string selection_id, state, platform, avatar_name, upload_setting_id, output_prefab_guid, visibility;
    }

    public static class KaihenReviewSelection {
        public const int SchemaVersion = 1;
        public const string SettingDirectory = "Assets/Uploader/KaihenFactory";

        static string RequireDisplayName(string value) {
            var trimmed = (value ?? "").Trim();
            if (trimmed.Length == 0 || Guid.TryParseExact(trimmed, "D", out _))
                throw new InvalidOperationException("選択したコーデのアバター名が未設定または内部IDのみです。GUIで確認してから再同期してください。");
            return trimmed;
        }

        static HashSet<string> RequirePlatforms(string[] platforms) {
            var values = platforms ?? Array.Empty<string>();
            if (values.Length == 0)
                throw new InvalidOperationException("選択したコーデのプラットフォームが未確認です。再同期して選び直してください。");
            var result = new HashSet<string>(StringComparer.Ordinal);
            foreach (var raw in values) {
                var platform = (raw ?? "").Trim();
                if (platform != "windows" && platform != "quest" && platform != "ios" || !result.Add(platform))
                    throw new InvalidOperationException("選択したコーデのプラットフォームが未確認または不正です。再同期して選び直してください。");
            }
            return result;
        }

        static void RequireVisibility(string value) {
            var visibility = (value ?? "").Trim();
            if (visibility != "private" && visibility != "public")
                throw new InvalidOperationException("選択したコーデの公開範囲が未確認または不正です。再同期して選び直してください。");
        }

        // Returns the explicitly selected selection IDs only when every requested
        // ID is unique, valid, present in the same catalog the manifest was built
        // from, and still cau_registered on every platform row.
        public static List<string> Validate(
            ReviewSelectionManifest manifest,
            IEnumerable<ReviewCatalogRow> catalogRows,
            string actualCatalogSha256) {
            if (manifest == null || manifest.schema_version != SchemaVersion)
                throw new InvalidOperationException("送信対象の確認情報が不正です。GUIで選び直してください。");
            if (string.IsNullOrEmpty(manifest.catalog_sha256) ||
                string.IsNullOrEmpty(actualCatalogSha256) ||
                !string.Equals(manifest.catalog_sha256.Trim(), actualCatalogSha256.Trim(), StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("送信対象の一覧が変わりました。GUIで送信対象を選び直してください。");
            var requested = manifest.selection_ids ?? Array.Empty<string>();
            if (requested.Length == 0)
                throw new InvalidOperationException("送信対象が選択されていません。GUIで送信するコーデを1件以上選んでください。");
            var selected = new List<string>();
            var seen = new HashSet<string>(StringComparer.Ordinal);
            foreach (var raw in requested) {
                if (string.IsNullOrEmpty(raw) ||
                    !Guid.TryParseExact(raw, "D", out var parsed) ||
                    parsed.ToString("D") != raw)
                    throw new InvalidOperationException("送信対象に無効なIDが含まれています。GUIで選び直してください。");
                if (!seen.Add(raw))
                    throw new InvalidOperationException("送信対象に同じコーデが重複しています。GUIで選び直してください。");
                selected.Add(raw);
            }
            var targets = manifest.targets ?? Array.Empty<ReviewSelectionTarget>();
            if (targets.Length != selected.Count)
                throw new InvalidOperationException("送信対象の確認情報が一致しません。GUIで選び直してください。");
            var targetById = new Dictionary<string, ReviewSelectionTarget>(StringComparer.Ordinal);
            foreach (var target in targets) {
                if (target == null ||
                    string.IsNullOrEmpty(target.selection_id) ||
                    !seen.Contains(target.selection_id) ||
                    targetById.ContainsKey(target.selection_id))
                    throw new InvalidOperationException("送信対象の確認情報が一致しません。GUIで選び直してください。");
                targetById[target.selection_id] = target;
            }
            var rows = (catalogRows ?? Enumerable.Empty<ReviewCatalogRow>())
                .Where(row => row != null)
                .ToList();
            foreach (var id in selected) {
                var group = rows.Where(row => row.selection_id == id).ToList();
                if (group.Count == 0)
                    throw new InvalidOperationException("選択したコーデがカタログに見つかりません。再同期して選び直してください。");
                var expectedSetting = SettingDirectory + "/" + id + ".asset";
                var target = targetById[id];
                if (target.upload_setting_id != expectedSetting || string.IsNullOrEmpty(target.output_prefab_guid))
                    throw new InvalidOperationException("送信対象の確認情報が一致しません。GUIで選び直してください。");
                var targetAvatar = RequireDisplayName(target.avatar_name);
                RequireVisibility(target.visibility);
                var targetVisibility = target.visibility.Trim();
                var targetPlatforms = RequirePlatforms(target.platforms);
                var seenPlatforms = new HashSet<string>(StringComparer.Ordinal);
                foreach (var row in group) {
                    if (row.state != "cau_registered")
                        throw new InvalidOperationException("選択したコーデは送信対象ではなくなりました（取消・除外・上書き済み）。再同期して選び直してください。");
                    if (row.upload_setting_id != expectedSetting ||
                        row.upload_setting_id != target.upload_setting_id)
                        throw new InvalidOperationException("選択したコーデのCAU設定が一致しません。再同期して選び直してください。");
                    if (string.IsNullOrEmpty(row.output_prefab_guid) ||
                        row.output_prefab_guid != target.output_prefab_guid)
                        throw new InvalidOperationException("選択したコーデの出力が変わりました。再同期して選び直してください。");
                    var rowAvatar = RequireDisplayName(row.avatar_name);
                    if (rowAvatar != targetAvatar)
                        throw new InvalidOperationException("選択したコーデのアバター名がプラットフォーム間で一致しません。再同期して選び直してください。");
                    RequireVisibility(row.visibility);
                    if ((row.visibility ?? "").Trim() != targetVisibility)
                        throw new InvalidOperationException("選択したコーデの公開範囲がプラットフォーム間で一致しません。再同期して選び直してください。");
                    var rowPlatform = (row.platform ?? "").Trim();
                    if ((rowPlatform != "windows" && rowPlatform != "quest" && rowPlatform != "ios") ||
                        !targetPlatforms.Contains(rowPlatform))
                        throw new InvalidOperationException("選択したコーデのプラットフォームが確認情報と一致しません。再同期して選び直してください。");
                    seenPlatforms.Add(rowPlatform);
                }
                if (!seenPlatforms.SetEquals(targetPlatforms))
                    throw new InvalidOperationException("選択したコーデのプラットフォームが確認情報と一致しません。再同期して選び直してください。");
            }
            return selected;
        }
    }
}
