{{ config(materialized='view') }}

{# Public BOOTH item JSON (booth.pm/ja/items/<id>.json): wish-list count as the public demand signal. #}
select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/booth_item_demand.ndjson',
    columns = {booth_item_id: 'varchar', name: 'varchar', shop_subdomain: 'varchar', price_jpy: 'bigint',
               published_at: 'varchar', wish_lists_count: 'bigint', past_purchase_count: 'bigint',
               source_url: 'varchar', retrieved_on: 'varchar'}
)
