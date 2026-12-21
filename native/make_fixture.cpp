#include <BRep_Builder.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeCone.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <BRepPrimAPI_MakeSphere.hxx>
#include <BRepPrimAPI_MakeWedge.hxx>
#include <BRepTools.hxx>
#include <Geom_BSplineSurface.hxx>
#include <IGESControl_Writer.hxx>
#include <STEPControl_Writer.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Shape.hxx>
#include <gp_Trsf.hxx>
#include <gp_Ax2.hxx>

#include <cmath>
#include <string_view>

namespace {
TopoDS_Shape cylinders(int count) {
    // Repeat a curved part at different locations to exceed the budget at
    // normal detail while still fitting with the coarser tessellation.
    const auto cylinder = BRepPrimAPI_MakeCylinder(0.55, 1.0).Shape();
    BRep_Builder builder;
    TopoDS_Compound assembly;
    builder.MakeCompound(assembly);
    for (int i = 0; i < count; ++i) {
        gp_Trsf transform;
        transform.SetTranslation(gp_Vec(1.4 * (i % 80), 1.4 * (i / 80), 0.0));
        builder.Add(assembly, cylinder.Moved(TopLoc_Location(transform)));
    }
    return assembly;
}
}

int main(int argc, char** argv) {
    if (argc != 2 && argc != 3) return 1;
    const std::string_view option = argc == 3 ? argv[2] : "";
    if (option == "--iges" || option == "--brep") {
        const auto shape = BRepPrimAPI_MakeCylinder(4.0, 12.0).Shape();
        if (option == "--brep") return BRepTools::Write(shape, argv[1]) ? 0 : 1;
        // The helper must convert inch-authored IGES back to millimeters.
        IGESControl_Writer writer("INCH", 1);
        return writer.AddShape(shape) && writer.Write(argv[1]) ? 0 : 1;
    }
    if (argc == 3 && option != "--preview" && option != "--pair" &&
        option != "--hole" && option != "--wedge" &&
        option != "--sphere" && option != "--cone" && option != "--spline") return 1;
    auto shape = option == "--preview" ? cylinders(14000) : BRepPrimAPI_MakeBox(20.0, 10.0, 6.0).Shape();
    if (option == "--pair") shape = cylinders(2);
    if (option == "--sphere") shape = BRepPrimAPI_MakeSphere(2.0).Shape();
    if (option == "--cone") shape = BRepPrimAPI_MakeCone(3.0, 0.0, 4.0).Shape();
    if (option == "--spline") {
        // Same box, with the top plane expressed as a polynomial patch.
        BRepPrimAPI_MakeBox box(20.0, 10.0, 6.0);
        shape = box.Shape();
        TColgp_Array2OfPnt poles(1, 4, 1, 4);
        for (int i = 0; i < 4; ++i)
            for (int j = 0; j < 4; ++j)
                poles(i+1, j+1) = gp_Pnt(i*20.0/3, j*10.0/3, 6.0);
        TColStd_Array1OfReal u(1, 2), v(1, 2);
        u(1) = v(1) = 0;
        u(2) = 20;
        v(2) = 10;
        TColStd_Array1OfInteger mult(1, 2);
        mult.Init(4);
        BRep_Builder().UpdateFace(box.TopFace(), new Geom_BSplineSurface(poles, u, v, mult, mult, 3, 3),
                                  TopLoc_Location(), 1e-7);
    }
    if (option == "--wedge") {
        // A 6 mm rise over 6√3 mm gives a 30° slope relative to the base.
        shape = BRepPrimAPI_MakeWedge(20.0, 6.0 * std::sqrt(3.0), 6.0,
                                     0.0, 0.0, 20.0, 0.0).Shape();
    }
    if (option == "--hole") {
        const auto drill = BRepPrimAPI_MakeCylinder(
            gp_Ax2(gp_Pnt(10.0, 5.0, -1.0), gp::DZ()), 2.0, 8.0).Shape();
        BRepAlgoAPI_Cut cut(shape, drill);
        if (!cut.IsDone()) return 1;
        shape = cut.Shape();
    }
    STEPControl_Writer writer;
    if (writer.Transfer(shape, STEPControl_AsIs) != IFSelect_RetDone) return 1;
    return writer.Write(argv[1]) == IFSelect_RetDone ? 0 : 1;
}
