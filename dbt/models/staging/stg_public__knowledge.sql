{{ config(materialized='view') }}
{# One-way public VRChat/Unity knowledge entries (official VPM releases, public docs, and compatibility/troubleshooting advisories).
   Deduplicated by (source_url, content_hash). External items never alter local issue resolution or prefab verification. #}
with raw as (
    select * from read_ndjson(
        '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/public_knowledge.ndjson',
        columns = {
            entry_id: 'varchar',
            kind: 'varchar',
            source_url: 'varchar',
            source_title: 'varchar',
            published_at: 'varchar',
            updated_at: 'varchar',
            tool_name: 'varchar',
            tool_version: 'varchar',
            installed_version: 'varchar',
            update_available: 'boolean',
            symptom: 'varchar',
            apply_condition: 'varchar',
            remedy_candidates: 'varchar[]',
            error_codes: 'varchar[]',
            keywords: 'varchar[]',
            stage: 'varchar',
            evidence_type: 'varchar',
            outfit_product_id: 'varchar',
            avatar_product_id: 'varchar',
            content_hash: 'varchar'
        }
    )
)
select
    entry_id,
    kind,
    source_url,
    source_title,
    nullif(trim(coalesce(published_at, '')), '') as published_at,
    coalesce(nullif(trim(coalesce(updated_at, '')), ''), nullif(trim(coalesce(published_at, '')), '')) as updated_at,
    nullif(trim(coalesce(tool_name, '')), '') as tool_name,
    nullif(trim(coalesce(tool_version, '')), '') as tool_version,
    nullif(trim(coalesce(installed_version, '')), '') as installed_version,
    coalesce(update_available, false) as update_available,
    symptom,
    nullif(trim(coalesce(apply_condition, '')), '') as apply_condition,
    coalesce(remedy_candidates, cast([] as varchar[])) as remedy_candidates,
    coalesce(error_codes, cast([] as varchar[])) as error_codes,
    coalesce(keywords, cast([] as varchar[])) as keywords,
    nullif(trim(coalesce(stage, '')), '') as stage,
    coalesce(nullif(trim(coalesce(evidence_type, '')), ''), 'public_knowledge_note') as evidence_type,
    nullif(trim(coalesce(outfit_product_id, '')), '') as outfit_product_id,
    nullif(trim(coalesce(avatar_product_id, '')), '') as avatar_product_id,
    content_hash
from raw
where nullif(trim(coalesce(source_url, '')), '') is not null
  and nullif(trim(coalesce(symptom, '')), '') is not null
qualify row_number() over (
    partition by source_url, content_hash
    order by coalesce(updated_at, published_at) desc nulls last, entry_id
) = 1
