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
    select i.selection_id, e.request_hash, i.symptom, i.issue_id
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
        result.scale_compensation, result.sdk_autofix_applied, result.validation_warnings,
        c.blueprint_id as confirmed_blueprint, c.cau_confirmed,
        h.blueprint_id as historical_blueprint, h.selection_id is not null as historical_upload,
        s.issue_id, s.symptom
    from requests r
left join {{ ref('stg_local__results') }} result
  on r.artifact_selection_id = result.selection_id
left join confirmed c on c.selection_id = r.artifact_selection_id and c.request_hash = result.request_hash
    and c.platform = r.platform and c.output_prefab_guid = result.output_prefab_guid
    and c.upload_setting_id = result.upload_setting_id and c.prefab_sha256 = result.current_prefab_sha256
left join historical h on h.selection_id = r.artifact_selection_id and h.request_hash = result.request_hash
    and h.platform = r.platform and h.output_prefab_guid = result.output_prefab_guid
    and h.upload_setting_id = result.upload_setting_id
left join stopped s on s.selection_id = r.artifact_selection_id and s.request_hash = result.request_hash
where r.is_current
), classified as (
    select *, case
        when decision = 'dismissed' then 'dismissed'
        when registered and (prefab_missing or cau_missing) then 'output_missing'
        when registered and confirmed_blueprint is not null
            then case when cau_confirmed then 'upload_confirmed_cau' else 'upload_confirmed_manual' end
        when registered and historical_upload then 'upload_review_required'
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
        when 'upload_review_required' then 'Unityで確認'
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
    scale_compensation, sdk_autofix_applied, validation_warnings,
    case when state = 'dismissed' then null
         when registered and prefab_missing
            then 'Generated prefab or matching GUID is missing. Preserve the recorded output and reconcile in Unity.'
         when registered and cau_missing
            then 'Recorded CAU setting or its meta is missing. Reconcile in Unity before uploading.'
         when state = 'upload_review_required' and registered
            then 'Prior upload exists; current prefab or dependencies changed or are unverified. Review in Unity before uploading.'
         when state = 'compatibility_unconfirmed' then 'この予約には衣装の試着実行確認がありません。予約を取り消し、衣装とPrefabを選び直して確認してください。'
         when decision = 'accepted' and not coalesce(registered, false) then symptom
    end as stop_reason,
    case when registered then coalesce(confirmed_blueprint, historical_blueprint) end as blueprint_id
from classified
