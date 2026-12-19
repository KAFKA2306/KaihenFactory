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
    }
}
