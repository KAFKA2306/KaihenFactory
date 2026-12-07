select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/local_mochifitter_configs.ndjson',
    columns = {
        file_name: 'varchar',
        config_kind: 'varchar',
        source_char_key: 'varchar',
        target_char_key: 'varchar',
        is_temp: 'boolean'
    }
)
