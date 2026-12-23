// Independent HarfBuzz oracle. Output is in font units, clusters in UTF-8 bytes.
#include <hb.h>
#include <hb-ot.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc != 9) return 2;
    hb_blob_t *data = hb_blob_create_from_file_or_fail(argv[1]);
    if (!data) return 3;
    hb_face_t *face = hb_face_create(data, atoi(argv[2]));
    hb_font_t *font = hb_font_create(face);
    hb_ot_font_set_funcs(font);
    int upem = hb_face_get_upem(face);
    hb_font_set_scale(font, upem, upem);
    hb_variation_t axis;
    if (*argv[3]) {
        if (!hb_variation_from_string(argv[3], -1, &axis)) return 4;
        hb_font_set_variations(font, &axis, 1);
    }
    hb_buffer_t *buf = hb_buffer_create();
    hb_buffer_add_utf8(buf, argv[8], -1, 0, -1);
    hb_buffer_set_direction(buf, hb_direction_from_string(argv[4], -1));
    hb_buffer_set_script(buf, hb_script_from_string(argv[5], -1));
    hb_buffer_set_language(buf, hb_language_from_string(argv[6], -1));
    hb_feature_t feature;
    if (*argv[7] && !hb_feature_from_string(argv[7], -1, &feature)) return 5;
    hb_shape(font, buf, &feature, *argv[7] ? 1 : 0);
    unsigned count;
    hb_glyph_info_t *ids = hb_buffer_get_glyph_infos(buf, &count);
    hb_glyph_position_t *pos = hb_buffer_get_glyph_positions(buf, NULL);
    printf("%s %d\n", hb_version_string(), upem);
    for (unsigned i=0; i<count; i++) {
        if (!ids[i].codepoint) return 6;
        printf("%u %u %d %d %d %d\n", ids[i].codepoint, ids[i].cluster,
               pos[i].x_advance, pos[i].y_advance, pos[i].x_offset, pos[i].y_offset);
    }
    hb_buffer_destroy(buf);
    hb_font_destroy(font);
    hb_face_destroy(face);
    hb_blob_destroy(data);
    return 0;
}
