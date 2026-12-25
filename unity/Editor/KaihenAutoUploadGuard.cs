using System;

namespace KaihenFactory {
    // Pure, dependency-free fail-closed guard for the opt-in Item 390
    // auto-upload route. It never touches credentials, tokens, cookies, or
    // VRChat network APIs; it only enforces safety preconditions before
    // Batch.AutoUploadSelected may proceed (or stop in --dry-run mode).
    [Serializable]
    public sealed class AutoUploadOptions {
        public bool opt_in;
        public string owner_confirm_token;
        public string visibility;
        public bool allow_public_override;
        public bool dry_run;
    }

    [Serializable]
    public sealed class AutoUploadGuardResult {
        public bool allowed;
        public bool dry_run;
        public string enforced_visibility;
        public string selection_id;
        public string platform;
        public string blueprint_id;
        public string output_sha256;
        public string reason;
    }

    public static class KaihenAutoUploadGuard {
        public const string RequiredConfirmToken = "I_OWN_THIS_AVATAR_OR_WORLD";
        public const string DefaultVisibility = "private";

        public static void ValidateOptIn(bool optIn, string confirmToken) {
            if (!optIn)
                throw new InvalidOperationException("Auto-upload is disabled by default. Explicit opt-in is required.");
            if (!string.Equals((confirmToken ?? "").Trim(), RequiredConfirmToken, StringComparison.Ordinal))
                throw new InvalidOperationException("Explicit owner confirmation token is missing or invalid.");
        }

        public static string EnforceVisibility(string requestedVisibility, bool allowPublicOverride = false) {
            var visibility = (requestedVisibility ?? "").Trim();
            if (visibility.Length == 0)
                return DefaultVisibility;
            if (string.Equals(visibility, "private", StringComparison.Ordinal))
                return "private";
            if (string.Equals(visibility, "public", StringComparison.Ordinal)) {
                if (!allowPublicOverride)
                    throw new InvalidOperationException("Auto-upload enforces 'private' by default. 'public' requires explicit override.");
                return "public";
            }
            throw new InvalidOperationException("Invalid visibility value for auto-upload: " + visibility);
        }

        public static void ValidateOwnership(bool isLoggedIn, string currentUserId, string existingAuthorId) {
            if (!isLoggedIn || string.IsNullOrWhiteSpace(currentUserId))
                throw new InvalidOperationException("VRChat SDK is not logged in (or waiting for 2FA). Stop and complete login manually.");
            var author = (existingAuthorId ?? "").Trim();
            if (author.Length > 0 && !string.Equals(author, currentUserId.Trim(), StringComparison.Ordinal))
                throw new InvalidOperationException("OwnershipException: Target author does not match the currently logged-in owner.");
        }

        public static void ValidateFaceEmoClean(int editorOnlyComponentCount) {
            if (editorOnlyComponentCount > 0)
                throw new InvalidOperationException(
                    "FaceEmo editor-only components remain on the upload target (" + editorOnlyComponentCount + ").");
        }

        public static void ValidateLockAndIdle(bool writerLockHeld, bool uploadInProgress) {
            if (!writerLockHeld)
                throw new InvalidOperationException("Library/KaihenFactory/writer.lock must be held before auto-upload.");
            if (uploadInProgress)
                throw new InvalidOperationException("Another VRChat upload is already in progress.");
        }

        public static AutoUploadGuardResult Evaluate(
            AutoUploadOptions options,
            bool isLoggedIn,
            string currentUserId,
            string existingAuthorId,
            int faceEmoEditorComponentCount,
            bool writerLockHeld,
            bool uploadInProgress,
            string selectionId,
            string platform,
            string blueprintId,
            string outputSha256) {
            if (options == null)
                throw new InvalidOperationException("Auto-upload options are required.");

            ValidateOptIn(options.opt_in, options.owner_confirm_token);
            ValidateLockAndIdle(writerLockHeld, uploadInProgress);
            ValidateOwnership(isLoggedIn, currentUserId, existingAuthorId);
            ValidateFaceEmoClean(faceEmoEditorComponentCount);
            var visibility = EnforceVisibility(options.visibility, options.allow_public_override);

            return new AutoUploadGuardResult {
                allowed = true,
                dry_run = options.dry_run,
                enforced_visibility = visibility,
                selection_id = (selectionId ?? "").Trim(),
                platform = (platform ?? "").Trim(),
                blueprint_id = (blueprintId ?? "").Trim(),
                output_sha256 = (outputSha256 ?? "").Trim(),
                reason = options.dry_run ? "dry_run_passed_all_guards" : "guards_passed",
            };
        }
    }
}
