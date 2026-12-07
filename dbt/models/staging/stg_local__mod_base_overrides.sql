select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/mod_base_overrides.ndjson',
    columns = {
        avatar_prefab_guid: 'varchar',
        strip_base_clothing: 'boolean',
        remove_objects: 'varchar[]',
        keep_objects: 'varchar[]',
        updated_at: 'varchar'
    }
)
