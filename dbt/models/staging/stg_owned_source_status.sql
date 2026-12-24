{{ config(materialized='view') }}

{# Per-source readiness written by owned_avatar_sources.refresh_owned_avatar_sources.
   ready = false means the source was not read this run; its rows must not be read as "absent". #}
select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/owned_source_status.ndjson',
    columns = {source: 'varchar', ready: 'boolean', error: 'varchar', row_count: 'bigint', checked_on: 'varchar'}
)
