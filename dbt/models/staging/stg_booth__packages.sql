select *
from read_ndjson(
    '{{ env_var("UNITY_PROJECT_ROOT") | replace("\\\\", "/") | replace("'", "''") }}/Library/KaihenFactory/sources/packages.ndjson',
    columns = {product_key: 'varchar', package_path: 'varchar', sha256: 'varchar', source: 'varchar'}
)
