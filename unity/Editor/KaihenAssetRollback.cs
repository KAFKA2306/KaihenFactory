using System;
using System.Collections.Generic;

namespace KaihenFactory
{
    /// <summary>
    /// Orders created Unity asset paths for rollback cleanup.
    ///
    /// Assets are tracked in dependency order: generated dependencies (Face Emo
    /// project, generated FX/menu, generated FaceEmoPrefab folder) are recorded
    /// before the saved avatar Variant that references them. Deleting the
    /// Variant first prevents Unity from reimporting it against an already
    /// deleted nested prefab and logging a spurious
    /// "Missing Nested Prefab Asset: FaceEmoPrefab" warning.
    /// </summary>
    internal static class KaihenAssetRollback
    {
        internal static List<string> DeletionOrder(IList<string> createdAssets)
        {
            var order = new List<string>();
            if (createdAssets == null) return order;
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            for (var i = createdAssets.Count - 1; i >= 0; i--)
            {
                var assetPath = createdAssets[i];
                if (string.IsNullOrWhiteSpace(assetPath)) continue;
                var key = assetPath.Replace('\\', '/').TrimEnd('/');
                if (key.Length == 0 || !seen.Add(key)) continue;
                order.Add(assetPath);
            }
            return order;
        }
    }
}
