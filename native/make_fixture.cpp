#include <BRep_Builder.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <STEPControl_Writer.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Shape.hxx>
#include <gp_Trsf.hxx>

#include <string_view>

namespace {
TopoDS_Shape preview_fixture() {
    // Repeat a curved part at different locations to exceed the budget at
    // normal detail while still fitting with the coarser tessellation.
    const auto cylinder = BRepPrimAPI_MakeCylinder(0.55, 1.0).Shape();
    BRep_Builder builder;
    TopoDS_Compound assembly;
    builder.MakeCompound(assembly);
    for (int i = 0; i < 14000; ++i) {
        gp_Trsf transform;
        transform.SetTranslation(gp_Vec(1.4 * (i % 80), 1.4 * (i / 80), 0.0));
        builder.Add(assembly, cylinder.Moved(TopLoc_Location(transform)));
    }
    return assembly;
}
}

int main(int argc, char** argv) {
    const bool preview = argc == 3 && std::string_view(argv[2]) == "--preview";
    if (argc != 2 && !preview) return 1;
    const auto shape = preview ? preview_fixture() : BRepPrimAPI_MakeBox(20.0, 10.0, 6.0).Shape();
    STEPControl_Writer writer;
    if (writer.Transfer(shape, STEPControl_AsIs) != IFSelect_RetDone) return 1;
    return writer.Write(argv[1]) == IFSelect_RetDone ? 0 : 1;
}
