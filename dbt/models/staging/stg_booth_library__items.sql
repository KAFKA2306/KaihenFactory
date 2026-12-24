{{ config(materialized='view') }}

{# BOOTH Library Manager registered items (owned). Written by owned_avatar_sources.booth_library_rows from a read-only copy. #}
select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/booth_library_items.ndjson',
    columns = {booth_item_id: 'varchar', name: 'varchar', shop_subdomain: 'varchar', shop_name: 'varchar',
               sub_category_id: 'bigint', sub_category: 'varchar', parent_category: 'varchar',
               published_at: 'varchar', adult: 'boolean', tags: 'varchar[]'}
)
