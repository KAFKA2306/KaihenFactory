select *
from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/packages.ndjson',
    columns = {product_key: 'varchar', package_path: 'varchar', sha256: 'varchar', source: 'varchar'}
)
