@cad
Feature: Periodic closed B-spline STEP surfaces and axis placement sanitization
  As a CNC Machinist
  I want STEP solids with closed periodic B-spline surfaces and omitted negative-X placement reference directions to import cleanly
  So that sculpted rotational geometry from external CAD systems tessellates accurately without degenerate normals or missing faces

  Scenario: Importing a STEP solid with a closed periodic B-spline surface and negative-X omitted-reference placement tessellates cleanly
    Given a periodic closed B-spline STEP sleeve file on disk with a negative-X omitted-reference placement and generated dimensions
    When I import the periodic B-spline STEP file
    Then the periodic B-spline STEP model imports with valid finite bounds, outward surface normals, and closed periodic faces

  Scenario: Importing a slanted-cap closed periodic B-spline STEP tube unwraps its non-planar periodic seam cleanly
    Given a slanted-cap periodic closed B-spline STEP tube file on disk with generated dimensions
    When I import the slanted-cap periodic B-spline STEP tube file
    Then the slanted-cap periodic B-spline STEP tube imports with valid finite bounds and non-planar periodic tessellation
