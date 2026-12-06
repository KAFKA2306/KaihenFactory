select *
from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/assets.ndjson',
    columns = {
        guid: 'varchar',
        asset_path: 'varchar',
        asset_type: 'varchar',
        importer: 'varchar',
        source_scope: 'varchar',
        package_name: 'varchar',
        package_version: 'varchar',
        asset_sha256: 'varchar',
        dependency_guids: 'varchar[]',
        script_guids: 'varchar[]'
    }
)
