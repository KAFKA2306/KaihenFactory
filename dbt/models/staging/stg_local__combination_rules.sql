select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/combination_rules.ndjson',
    columns = {
        rule_id: 'varchar',
        avatar_product_key: 'varchar',
        avatar_prefab_guid: 'varchar',
        item_product_key: 'varchar',
        item_prefab_guid: 'varchar',
        strip_base_clothing: 'boolean',
        mod_base_remove_objects: 'varchar[]',
        mod_base_keep_objects: 'varchar[]',
        remove_objects: 'varchar[]',
        item_remove_objects: 'varchar[]',
        overrides: 'struct(kind varchar, target_path varchar, name varchar, value double, enabled boolean, rgba double[])[]',
        floor_adjust_offset: 'double',
        note: 'varchar',
        source: 'varchar',
        updated_at: 'varchar'
    }
)
