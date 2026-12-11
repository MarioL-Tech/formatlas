#include <BRepPrimAPI_MakeBox.hxx>
#include <STEPControl_Writer.hxx>
#include <TopoDS_Shape.hxx>

int main(int argc, char** argv) {
    if (argc != 2) return 1;
    STEPControl_Writer writer;
    if (writer.Transfer(BRepPrimAPI_MakeBox(20.0, 10.0, 6.0).Shape(), STEPControl_AsIs)
        != IFSelect_RetDone) return 1;
    return writer.Write(argv[1]) == IFSelect_RetDone ? 0 : 1;
}
