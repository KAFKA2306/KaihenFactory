using System;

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
