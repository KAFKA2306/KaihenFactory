select *
from read_ndjson(
    '{{ env_var("KAIHEN_DATA_ROOT") | replace("'", "''") }}/sources/prefab_inspections.ndjson',
    columns = {
        cache_key: 'varchar',
        source_kind: 'varchar',
        package_sha256: 'varchar',
        prefab_guid: 'varchar',
        prefab_path: 'varchar',
        prefab_asset_type: 'varchar',
        has_avatar_descriptor: 'boolean',
        has_pipeline_manager: 'boolean',
        has_animator: 'boolean',
        is_humanoid: 'boolean',
        has_skinned_mesh: 'boolean',
        has_mesh_renderer: 'boolean',
        has_modular_avatar: 'boolean',
        has_vrcfury: 'boolean',
        preview_png: 'boolean',
        missing_scripts: 'bigint',
        preview_source: 'varchar',
        preview_reason: 'varchar',
        error: 'varchar',
        source_prefab_chain: 'varchar[]',
        nested_prefabs: 'varchar[]',
        blendshapes: 'varchar[]',
        materials: 'varchar[]',
        attachable_paths: 'varchar[]',
        renderer_nodes: 'struct(path varchar, name varchar, renderer_type varchar, active boolean, material_names varchar[], shader_names varchar[], vertex_count bigint, bone_count bigint, null_bone_count bigint, missing_material_slots bigint, bounds_center double[], bounds_size double[])[]'
    }
)
