{{ config(materialized='view') }}

{# Public BOOTH search results for "<avatar term> もちふぃった" (item cards, truncated titles). #}
select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/booth_profile_search.ndjson',
    columns = {search_term: 'varchar', query: 'varchar', position: 'bigint', booth_item_id: 'varchar',
               title_truncated: 'varchar', shop_brand: 'varchar', category_id: 'varchar',
               price_jpy_text: 'varchar', source_url: 'varchar', retrieved_on: 'varchar'}
)
