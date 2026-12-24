{{ config(materialized='view') }}

{# External community compatibility sheet, all four tabs (gviz CSV). Not official. #}
select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/mochifitter_community_sheet.ndjson',
    columns = {tab: 'varchar', row_no: 'bigint', avatar_name: 'varchar', shop_name: 'varchar',
               status: 'varchar', creator_name: 'varchar', provider_name: 'varchar',
               distribution: 'varchar', conversion_method: 'varchar', profile_url: 'varchar',
               notes: 'varchar', source_url: 'varchar', retrieved_on: 'varchar'}
)
