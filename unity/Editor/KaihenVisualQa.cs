using System;
using System.Text;

namespace KaihenFactory {
    // Deterministic material classification for 0-token Visual QA (Item 232).
    // Renderers that cannot contribute pixels (zero-scale helper meshes and
    // particle-like renderers with only null material slots) must not fail QA
    // as critical missing-material/Error-Shader, while actually drawn invalid
    // materials or Error Shaders keep failing QA.
    public static class KaihenVisualQa {
        public const float EffectiveZeroScaleEpsilon = 0.0001f;

        public enum MaterialIssueVerdict {
            Ok,
            Critical,
            IgnoredNonRendering,
        }

        public static bool IsEffectivelyZeroScale(float x, float y, float z) {
            if (float.IsNaN(x) || float.IsNaN(y) || float.IsNaN(z)) return true;
            return Math.Abs(x) < EffectiveZeroScaleEpsilon ||
                   Math.Abs(y) < EffectiveZeroScaleEpsilon ||
                   Math.Abs(z) < EffectiveZeroScaleEpsilon;
        }

        public static MaterialIssueVerdict ClassifyMaterialIssue(
            bool activeAndEnabled,
            bool renderableMeshRenderer,
            bool particleLikeRenderer,
            bool zeroScale,
            bool hasNullMaterialSlot,
            bool hasInvalidShader) {
            if (!activeAndEnabled) return MaterialIssueVerdict.Ok;
            if (!hasNullMaterialSlot && !hasInvalidShader) return MaterialIssueVerdict.Ok;
            if (particleLikeRenderer) {
                if (zeroScale) return MaterialIssueVerdict.IgnoredNonRendering;
                return hasInvalidShader ? MaterialIssueVerdict.Critical : MaterialIssueVerdict.IgnoredNonRendering;
            }
            if (!renderableMeshRenderer) return MaterialIssueVerdict.Ok;
            if (zeroScale) return MaterialIssueVerdict.IgnoredNonRendering;
            return MaterialIssueVerdict.Critical;
        }

        public sealed class MaterialIssueDetail {
            public string RendererPath = "";
            public string[] MaterialNames = Array.Empty<string>();
            public string[] ShaderNames = Array.Empty<string>();
            public string[] MaterialAssetPaths = Array.Empty<string>();
            public string PackageHint = "";
        }

        private static string JoinClues(string[] values, string fallback) {
            if (values == null || values.Length == 0) return fallback;
            var parts = new System.Collections.Generic.List<string>();
            foreach (var value in values) {
                if (string.IsNullOrWhiteSpace(value)) continue;
                var trimmed = value.Trim();
                if (!parts.Contains(trimmed)) parts.Add(trimmed);
            }
            return parts.Count == 0 ? fallback : string.Join(" / ", parts.ToArray());
        }

        public static string PackageHintFromAssetPath(string assetPath) {
            if (string.IsNullOrWhiteSpace(assetPath)) return "";
            var normalized = assetPath.Replace('\\', '/').Trim();
            var parts = normalized.Split(new[] { '/' }, StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length >= 2 && (parts[0] == "Packages" || parts[0] == "Assets")) {
                return parts[0] + "/" + parts[1];
            }
            return "";
        }

        // Turn renderer/material scan details into a natural Japanese explanation
        // that names the affected renderer, material, shader, asset path, and package hint.
        public static string FormatMaterialIssueMessage(
            MaterialIssueDetail[] details,
            int criticalRendererCount,
            float magentaRatio) {
            var sb = new StringBuilder();
            if (criticalRendererCount > 0) {
                sb.Append("描画に使うマテリアルが未設定か、シェーダーが壊れています。");
                var shown = 0;
                if (details != null) {
                    foreach (var detail in details) {
                        if (detail == null) continue;
                        if (shown >= 3) break;
                        if (shown > 0) sb.Append(" / ");
                        var renderer = string.IsNullOrWhiteSpace(detail.RendererPath) ? "名称不明" : detail.RendererPath.Trim();
                        sb.Append("レンダラー「").Append(renderer).Append("」");
                        sb.Append("のマテリアル「").Append(JoinClues(detail.MaterialNames, "未設定")).Append("」");
                        sb.Append("・シェーダー「").Append(JoinClues(detail.ShaderNames, "未設定")).Append("」");
                        var assetPaths = JoinClues(detail.MaterialAssetPaths, "");
                        if (assetPaths.Length > 0) sb.Append("・参照元「").Append(assetPaths).Append("」");
                        if (!string.IsNullOrWhiteSpace(detail.PackageHint)) {
                            sb.Append("・パッケージ候補「").Append(detail.PackageHint.Trim()).Append("」");
                        }
                        shown++;
                    }
                }
                if (criticalRendererCount > shown) {
                    if (shown > 0) sb.Append(" / ");
                    sb.Append("ほか ").Append((criticalRendererCount - shown).ToString()).Append(" 件");
                }
            } else if (magentaRatio > 0.002f) {
                sb.Append("4アングル試着の描画にマゼンタ色の異常が見つかりました");
                sb.Append("（検出率 ").Append(magentaRatio.ToString("P1")).Append("）。");
            }
            if (magentaRatio > 0.002f && criticalRendererCount > 0) {
                sb.Append(" マゼンタ色の検出率は ").Append(magentaRatio.ToString("P1")).Append(" です。");
            }
            sb.Append("衣装またはアバター側のマテリアル設定と同梱パッケージを確認してください。");
            return sb.ToString();
        }

        // Compute perspective camera distance so the full 3D AABB fits inside the
        // preview frustum even on its near face toward the camera (Item 255).
        public static float ComputePreviewCameraDistance(
            float extentsX, float extentsY, float extentsZ,
            float viewDirX, float viewDirY, float viewDirZ,
            float fovDegrees, float aspect, float distanceScale) {
            var vLen = (float)Math.Sqrt(viewDirX * viewDirX + viewDirY * viewDirY + viewDirZ * viewDirZ);
            var vx = vLen > 1e-5f ? viewDirX / vLen : 0f;
            var vy = vLen > 1e-5f ? viewDirY / vLen : 0f;
            var vz = vLen > 1e-5f ? viewDirZ / vLen : 1f;

            // right = Cross((0,1,0), vdir) = (vz, 0, -vx)
            var rx = vz;
            var ry = 0f;
            var rz = -vx;
            var rLen = (float)Math.Sqrt(rx * rx + rz * rz);
            if (rLen < 1e-5f) {
                rx = 1f;
                ry = 0f;
                rz = 0f;
            } else {
                rx /= rLen;
                rz /= rLen;
            }

            // up = Cross(vdir, right)
            var ux = vy * rz - vz * ry;
            var uy = vz * rx - vx * rz;
            var uz = vx * ry - vy * rx;

            var ex = Math.Abs(extentsX);
            var ey = Math.Abs(extentsY);
            var ez = Math.Abs(extentsZ);

            var halfW = Math.Abs(rx) * ex + Math.Abs(ry) * ey + Math.Abs(rz) * ez;
            var halfH = Math.Abs(ux) * ex + Math.Abs(uy) * ey + Math.Abs(uz) * ez;
            var halfD = Math.Abs(vx) * ex + Math.Abs(vy) * ey + Math.Abs(vz) * ez;

            var safeAspect = aspect > 0.5f ? aspect : 0.5f;
            var reqHalf = Math.Max(Math.Max(halfH, 0.12f), halfW / safeAspect);
            var tanHalfFov = (float)Math.Tan(fovDegrees * 0.5 * Math.PI / 180.0);
            if (tanHalfFov < 0.05f) tanHalfFov = 0.05f;
            return (reqHalf / tanHalfFov) * distanceScale + halfD;
        }
    }
}
