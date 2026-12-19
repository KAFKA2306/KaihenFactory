with requests as (
    select r.*,
        case when r.decision = 'dismissed' and nullif(trim(coalesce(r.supersedes_selection_id, '')), '') is not null
             then r.supersedes_selection_id
             else r.selection_id end as artifact_selection_id,
        unnest(platforms) as platform
    from {{ ref('stg_local__requests') }} r
    where r.decision in ('accepted', 'cancelled', 'dismissed') and r.is_current
), upload_evidence as (
    select *
    from {{ ref('stg_local__events') }}
    where event_type = 'upload' and source in ('manual_content_manager', 'cau_0_3_12') and upload_result = 'success'
      and regexp_full_match(blueprint_id, 'avtr_[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}')
), visual_approvals as (
    select selection_id, request_hash, lower(output_prefab_guid) as output_prefab_guid, prefab_sha256,
        bool_or(true) as visual_approved
    from {{ ref('stg_local__events') }}
    where event_type = 'visual_review_approved'
      and nullif(trim(coalesce(prefab_sha256, '')), '') is not null
    group by all
), confirmed as (
    select selection_id, request_hash, output_prefab_guid, prefab_sha256, upload_setting_id, platform,
        case when count(distinct blueprint_id) = 1 then min(blueprint_id) end as blueprint_id,
        bool_or(source = 'cau_0_3_12') as cau_confirmed
    from upload_evidence
    where dependency_state = 'match'
    group by all
), historical as (
    select selection_id, request_hash, output_prefab_guid, upload_setting_id, platform,
        case when count(distinct blueprint_id) = 1 then min(blueprint_id) end as blueprint_id
    from upload_evidence group by all
), stopped as (
    select i.selection_id, e.request_hash, i.symptom, i.resume_condition, i.issue_id,
        i.stage as stopped_stage
    from {{ ref('mart_issues') }} i
    join {{ ref('stg_local__events') }} e on e.event_id = i.last_event_id
    where i.state = 'open' and i.selection_id is not null and e.request_hash is not null
      and i.event_type in ('error', 'crash')
    qualify row_number() over (
        partition by i.selection_id, e.request_hash order by i.last_seen desc nulls last, i.last_event_id desc
    ) = 1
), joined as (
    select r.selection_id, r.artifact_selection_id, r.platform, r.avatar_name, r.decision, r.visibility,
        coalesce(len(r.items), 0) > 0 and (r.compatibility_confirmed is not true or coalesce(r.compatibility_source, '') not in ('manual', 'previous_upload', 'mochifitter')) as unconfirmed_outfit,
        r.decision in ('accepted', 'dismissed') and result.state = 'cau_registered' as registered,
        result.current_prefab_sha256 is null as prefab_missing,
        result.current_cau_present is not true as cau_missing,
        result.output_prefab_guid, result.upload_setting_id,
        result.requested_visibility, result.visibility_note,
        result.preview_status, result.preview_reason, result.preview_paths,
        coalesce(nullif(trim(result.visual_qa_status), ''), case when result.state = 'cau_registered' then 'unverified' end) as visual_qa_status,
        result.visual_qa_summary,
        coalesce(result.visual_qa_checks, cast([] as struct(code varchar, severity varchar, summary varchar, metric varchar)[])) as visual_qa_checks,
        coalesce(result.mod_base_applied_removals, cast([] as varchar[])) as mod_base_applied_removals,
        coalesce(result.mod_base_remaining_active, cast([] as varchar[])) as mod_base_remaining_active,
        coalesce(result.combination_rule_hits, cast([] as varchar[])) as combination_rule_hits,
        coalesce(result.auto_combination_adjustments, cast([] as varchar[])) as auto_combination_adjustments,
        coalesce(va.visual_approved, false) as visual_approved,
        coalesce(result.has_complete_previews, false) as has_complete_previews,
        result.scale_compensation, result.sdk_autofix_applied, result.validation_warnings,
        c.blueprint_id as confirmed_blueprint, c.cau_confirmed,
        h.blueprint_id as historical_blueprint, h.selection_id is not null as historical_upload,
        s.issue_id, s.symptom, s.resume_condition, s.stopped_stage
    from requests r
    left join {{ ref('stg_local__results') }} result
      on r.artifact_selection_id = result.selection_id
    left join visual_approvals va
      on va.selection_id = r.artifact_selection_id
     and va.request_hash = result.request_hash
     and va.output_prefab_guid = lower(result.output_prefab_guid)
     and va.prefab_sha256 = result.current_prefab_sha256
    left join confirmed c on c.selection_id = r.artifact_selection_id and c.request_hash = result.request_hash
        and c.platform = r.platform and c.output_prefab_guid = result.output_prefab_guid
        and c.upload_setting_id = result.upload_setting_id and c.prefab_sha256 = result.current_prefab_sha256
    left join historical h on h.selection_id = r.artifact_selection_id and h.request_hash = result.request_hash
        and h.platform = r.platform and h.output_prefab_guid = result.output_prefab_guid
        and h.upload_setting_id = result.upload_setting_id
    left join stopped s on s.selection_id = r.artifact_selection_id and s.request_hash = coalesce(result.request_hash, r.request_hash)
    where r.is_current
), classified as (
    select *, case
        when decision = 'dismissed' then 'dismissed'
        when registered and (prefab_missing or cau_missing) then 'output_missing'
        when registered and confirmed_blueprint is not null
            then case when cau_confirmed then 'upload_confirmed_cau' else 'upload_confirmed_manual' end
        when registered and historical_upload then 'upload_review_required'
        when registered and visual_qa_status = 'failed' then 'stopped'
        when registered and not (
            (visual_qa_status = 'passed' and has_complete_previews)
            or (visual_approved and has_complete_previews)
        ) then 'upload_review_required'
        when registered then 'cau_registered'
        when decision = 'accepted' and unconfirmed_outfit then 'compatibility_unconfirmed'
        when decision = 'accepted' and issue_id is not null then 'stopped'
        when decision = 'accepted' then 'pending'
        else decision end as state
    from joined
)
select selection_id, platform, avatar_name, state,
    case state
        when 'pending' then '改変待ち'
        when 'stopped' then '改変停止'
        when 'compatibility_unconfirmed' then '試着確認待ち'
        when 'output_missing' then '出力要確認'
        when 'cau_registered' then 'アップロード待ち'
        when 'upload_review_required' then case when historical_upload then 'Unityで確認' else '外観要確認' end
        when 'upload_confirmed_cau' then 'アップロード済み'
        when 'upload_confirmed_manual' then 'アップロード済み'
        when 'dismissed' then 'Upload対象外'
        when 'proposed' then '提案'
        when 'rejected' then '却下済み'
        when 'cancelled' then '取消済み'
        else '状態不明'
    end as progress_label,
    output_prefab_guid, upload_setting_id,
    coalesce(nullif(requested_visibility, ''), nullif(visibility, ''), 'private') as visibility,
    visibility_note,
    preview_status, preview_reason, preview_paths,
    visual_qa_status, visual_qa_summary, visual_qa_checks,
    mod_base_applied_removals, mod_base_remaining_active,
    combination_rule_hits, auto_combination_adjustments,
    visual_approved,
    has_complete_previews,
    (state = 'upload_review_required' and registered and not prefab_missing and not cau_missing
     and not historical_upload and has_complete_previews) as can_approve_visual,
    (state in ('cau_registered', 'output_missing', 'upload_review_required', 'stopped')) as can_dismiss,
    (state in ('pending', 'stopped', 'compatibility_unconfirmed')) as can_cancel,
    (state = 'stopped' and not coalesce(registered, false)
     and stopped_stage in ('Unity Batchmode', '生成結果の確定')) as can_resume_unity,
    stopped_stage,
    case state
        when 'cau_registered' then 'CAU準備完了'
        when 'upload_confirmed_cau' then 'アップロード済み'
        when 'upload_confirmed_manual' then 'アップロード済み'
        when 'upload_review_required' then case when historical_upload then 'Unityで確認' else '外観要確認' end
        when 'pending' then '試着作成待ち'
        when 'stopped' then '作成停止'
        when 'compatibility_unconfirmed' then '試着確認待ち'
        when 'output_missing' then '出力要確認'
        when 'dismissed' then 'Upload対象外'
        when 'cancelled' then '取消済み'
        else '状態不明'
    end as display_status_label,
    case
        when state = 'cau_registered'
            then '4アングル確認とアップロード準備 (CAU) が完了しています（VRChatのアップロード権限取得後にUnityから送信できます）。'
        when state in ('upload_confirmed_cau', 'upload_confirmed_manual')
            then 'VRChatへのアップロードを確認済みです。'
        when state = 'upload_review_required' and has_complete_previews and not historical_upload
            then '4アングル画像を確認し、問題なければ「外観OK（CAU準備完了へ）」でアップロード準備完了へ進めます。'
        when state = 'upload_review_required' and historical_upload
            then '過去アップロード後に構成が変わっています。Unityで内容を確認してください。'
        when state = 'upload_review_required'
            then '4アングル画像が揃っていません。「このコーデで再編集」から作り直すか、不要なら「Upload対象から外す」を押してください。'
        when state = 'pending'
            then '「保存済みを実行」で4アングル試着とアップロード準備 (CAU) を作成できます。'
        when state = 'compatibility_unconfirmed'
            then '試着確認が未チェックです。「このコーデで再編集」で選び直すか「予約を取り消す」で取り消してください。'
        when state = 'stopped' and not coalesce(registered, false)
             and stopped_stage in ('Unity Batchmode', '生成結果の確定')
            then '原因を確認し、条件を整えてから「Unity Batchmodeのみ再開」でインポート済み資産を再利用して再開できます。'
        when state = 'stopped'
            then '原因を確認し、条件を整えてから「保存済みを実行」で再開できます。'
        when state = 'dismissed'
            then 'Upload対象から除外済みです（生成アバターと履歴は保持されています）。'
        else ''
    end as action_hint,
    scale_compensation, sdk_autofix_applied, validation_warnings,
    case when state = 'dismissed' then null
         when registered and prefab_missing
            then '作成済みのアバターデータが見つからないか変更されています。元のファイルを残したまま、Unityで確認するか「このコーデで再編集」で作り直してください。'
         when registered and cau_missing
            then 'アップロード用の設定ファイル (CAU) が見つかりません。アップロード前にUnityで確認するか「このコーデで再編集」をお試しください。'
         when state = 'upload_review_required' and registered and historical_upload
            then '以前のアップロード後に構成や依存が変わっています。アップロード前にUnityで内容を確認してください。'
         when state = 'upload_review_required' and registered and visual_qa_status = 'review_required'
            then coalesce(nullif(visual_qa_summary, ''), '外観チェック (追加費用なし) で要注意箇所を検出しました。4アングル画像を確認して「外観OK（CAU準備完了へ）」または「このコーデで再編集」で調整してください。')
         when state = 'upload_review_required' and registered
            then '元服の自動除去または4アングル外観チェックが未検証のためアップロード対象から保留中です。「このコーデで再編集」で作り直すか、不要なら「Upload対象から外す」を押してください。'
         when state = 'compatibility_unconfirmed' then 'この予約には衣装の試着実行確認がありません。「このコーデで再編集」で選び直すか「予約を取り消す」で取り消してください。'
         when state = 'stopped' and not coalesce(registered, false)
              and nullif(trim(resume_condition), '') is not null
              and trim(resume_condition) is distinct from nullif(trim(symptom), '')
            then concat_ws(' / ', coalesce(nullif(symptom, ''), visual_qa_summary), '再開条件: ' || trim(resume_condition))
         when decision = 'accepted' and not coalesce(registered, false) then coalesce(nullif(symptom, ''), visual_qa_summary)
    end as stop_reason,
    case when registered then coalesce(confirmed_blueprint, historical_blueprint) end as blueprint_id
from classified
