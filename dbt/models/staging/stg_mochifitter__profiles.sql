{# MochiFitter community profile directory (pinned GitHub raw JSON). #}
select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/mochifitter_profiles.ndjson',
    columns = {avatar_product_id: 'varchar', avatar_name: 'varchar', profile_id: 'varchar', profile_version: 'varchar',
               download_product_id: 'varchar', download_url: 'varchar', free: 'boolean',
               official: 'boolean', forward: 'boolean', reverse: 'boolean', source: 'varchar'}
)
