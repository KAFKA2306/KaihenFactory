select * from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/free_candidates.ndjson',
    columns = {
        product_id: 'varchar',
        title: 'varchar',
        category: 'varchar',
        selection_role: 'varchar',
        price: 'bigint',
        like_count: 'bigint',
        compatible_avatars: 'varchar[]',
        tags: 'varchar[]',
        quest_compatible: 'boolean',
        author: 'varchar',
        thumbnail_url: 'varchar',
        booth_url: 'varchar'
    }
)
