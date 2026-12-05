select *
from read_ndjson(
    '{{ env_var("UNITY_PROJECT_ROOT") | replace("\\\\", "/") | replace("'", "''") }}/Library/KaihenFactory/sources/products.ndjson',
    columns = {product_key: 'varchar', booth_folder: 'varchar', product_id: 'varchar',
               name: 'varchar', product_type: 'varchar', purchased: 'boolean',
               saved: 'boolean', image_path: 'varchar', source: 'varchar', sha256: 'varchar'}
)
