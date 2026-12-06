select *
from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/products.ndjson',
    columns = {product_key: 'varchar', booth_folder: 'varchar', product_id: 'varchar',
               name: 'varchar', product_type: 'varchar', purchased: 'boolean',
               saved: 'boolean', image_uri: 'varchar', source: 'varchar',
               packages: 'struct(package_path varchar, source varchar, sha256 varchar, prefabs struct(guid varchar, path varchar, preview_png boolean, role_hint varchar, has_mesh_hint boolean, has_ma_or_vf_hint boolean)[], assets struct(guid varchar, path varchar)[], inspection_error varchar)[]'}
)
