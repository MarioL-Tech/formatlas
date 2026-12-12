#include <math.h>
#include <poppler.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void print_link(PopplerDocument *doc, const PopplerLinkMapping *link,
                       double width, double height, int pages)
{
    const PopplerAction *action = link->action;
    if (!action)
        return;
    int target_page = 0;
    const char *uri = NULL;
    if (action->type == POPPLER_ACTION_GOTO_DEST) {
        const PopplerDest *dest = action->goto_dest.dest;
        PopplerDest *named = NULL;
        if (dest && dest->type == POPPLER_DEST_NAMED)
            dest = named = poppler_document_find_dest(doc, dest->named_dest);
        if (dest && dest->type != POPPLER_DEST_UNKNOWN && dest->type != POPPLER_DEST_NAMED)
            target_page = dest->page_num;
        if (named)
            poppler_dest_free(named);
        if (target_page < 1 || target_page > pages)
            return;
    } else if (action->type == POPPLER_ACTION_URI) {
        uri = action->uri.uri;
        if (!uri || !g_utf8_validate(uri, -1, NULL) || strlen(uri) > 4096)
            return;
        // Keep document strings from introducing protocol fields or records.
        for (const char *p = uri; *p; ++p)
            if (g_ascii_iscntrl(*p))
                return;
        g_autoptr(GUri) web = g_uri_parse(uri, G_URI_FLAGS_NONE, NULL);
        if (!web || !g_uri_get_host(web) || !*g_uri_get_host(web)
            || g_uri_get_userinfo(web)
            || !(g_str_equal(g_uri_get_scheme(web), "https") || g_str_equal(g_uri_get_scheme(web), "http")))
            return;
    } else {
        return;
    }

    // Poppler returns rotated crop-box coordinates with the origin at the
    // bottom left. Match the top-left origin of the pdftoppm -cropbox raster.
    printf("%.9g\t%.9g\t%.9g\t%.9g\t", link->area.x1 / width,
           1 - link->area.y2 / height, link->area.x2 / width, 1 - link->area.y1 / height);
    if (uri)
        printf("uri\t%s\n", uri);
    else
        printf("page\t%d\n", target_page);
}

int main(int argc, char **argv)
{
    if (argc != 3)
        return EXIT_FAILURE;
    char *end;
    long index = strtol(argv[1], &end, 10);
    if (*end || index < 1 || index > G_MAXINT)
        return EXIT_FAILURE;

    // Start with a local filename, never a document-supplied URI.
    g_autofree char *path = g_canonicalize_filename(argv[2], NULL);
    g_autofree char *uri = g_filename_to_uri(path, NULL, NULL);
    if (!uri)
        return EXIT_FAILURE;
    g_autoptr(GError) error = NULL;
    PopplerDocument *doc = poppler_document_new_from_file(uri, NULL, &error);
    if (!doc) {
        if (error)
            fprintf(stderr, "%s\n", error->message);
        return EXIT_FAILURE;
    }
    PopplerPage *page = poppler_document_get_page(doc, (int)index - 1);
    int status = EXIT_FAILURE;
    if (page) {
        double width, height;
        poppler_page_get_size(page, &width, &height);
        if (isfinite(width) && isfinite(height) && width > 0 && height > 0) {
            const int pages = poppler_document_get_n_pages(doc);
            GList *links = poppler_page_get_link_mapping(page);
            unsigned count = 0;
            for (const GList *item = links; item && count < 1024; item = item->next, ++count)
                print_link(doc, item->data, width, height, pages);
            poppler_page_free_link_mapping(links);
            status = EXIT_SUCCESS;
        }
        g_object_unref(page);
    }
    g_object_unref(doc);
    return status;
}
