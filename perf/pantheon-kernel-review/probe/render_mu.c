#include <mupdf/fitz.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc == 1) {
        puts(FZ_VERSION);
        return 0;
    }
    if (argc != 4) return 2;
    fz_context *ctx = fz_new_context(NULL, NULL, FZ_STORE_UNLIMITED);
    if (!ctx) return 1;
    fz_register_document_handlers(ctx);
    fz_set_aa_level(ctx, atoi(argv[1]));
    fz_document *doc = NULL;
    fz_pixmap *image = NULL;
    fz_var(doc);
    fz_var(image);
    fz_try(ctx) {
        doc = fz_open_document(ctx, argv[2]);
        image = fz_new_pixmap_from_page_number(
            ctx, doc, 0, fz_scale(3, 3), fz_device_rgb(ctx), 0);
        fz_save_pixmap_as_png(ctx, image, argv[3]);
    }
    fz_always(ctx) {
        fz_drop_pixmap(ctx, image);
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
