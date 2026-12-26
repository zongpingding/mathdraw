// Render a page-space crop at an integer number of pixels per point.
#include <mupdf/fitz.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv)
{
    if (argc == 1) {
        puts(FZ_VERSION);
        return 0;
    }
    if (argc != 8 && argc != 9) {
        fprintf(stderr, "MuPDF %s. Usage: %s input.pdf output.png scale left top width height [aa]\n",
                FZ_VERSION, argv[0]);
        return 1;
    }
    int scale = atoi(argv[3]);
    int x = atoi(argv[4]) * scale, y = atoi(argv[5]) * scale;
    int w = atoi(argv[6]) * scale, h = atoi(argv[7]) * scale;
    fz_context *ctx = fz_new_context(NULL, NULL, FZ_STORE_DEFAULT);
    if (!ctx) return 1;
    fz_register_document_handlers(ctx);
    if (argc == 9) fz_set_aa_level(ctx, atoi(argv[8]));
    fz_try(ctx) {
        fz_document *doc = fz_open_document(ctx, argv[1]);
        fz_page *page = fz_load_page(ctx, doc, 0);
        fz_irect bounds = {x, y, x + w, y + h};
        fz_pixmap *pix = fz_new_pixmap_with_bbox(ctx, fz_device_rgb(ctx), bounds, NULL, 0);
        fz_clear_pixmap_with_value(ctx, pix, 255);
        fz_device *dev = fz_new_draw_device(ctx, fz_identity, pix);
        fz_run_page(ctx, page, dev, fz_scale(scale, scale), NULL);
        fz_close_device(ctx, dev);
        fz_save_pixmap_as_png(ctx, pix, argv[2]);
        fz_drop_device(ctx, dev);
        fz_drop_pixmap(ctx, pix);
        fz_drop_page(ctx, page);
        fz_drop_document(ctx, doc);
    }
    fz_catch(ctx) {
        fprintf(stderr, "%s\n", fz_caught_message(ctx));
        fz_drop_context(ctx);
        return 1;
    }
    fz_drop_context(ctx);
    return 0;
}
