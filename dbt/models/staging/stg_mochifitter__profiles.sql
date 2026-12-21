{{ config(materialized='view') }}

{# MochiFitter community profile directory (pinned GitHub raw JSON). #}
select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/mochifitter_profiles.ndjson',
    columns = {avatar_product_id: 'varchar', avatar_name: 'varchar', avatar_name_key: 'varchar',
               profile_id: 'varchar', profile_version: 'varchar',
               download_product_id: 'varchar', download_url: 'varchar', download_host: 'varchar',
               url_kind: 'varchar', free: 'boolean', pricing: 'varchar', price: 'varchar',
               official: 'boolean', forward: 'boolean', reverse: 'boolean', source: 'varchar'}
)
