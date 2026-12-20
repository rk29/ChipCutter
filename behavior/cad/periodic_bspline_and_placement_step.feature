@cad
Feature: Periodic closed B-spline STEP surfaces and axis placement sanitization
  As a CNC Machinist
  I want STEP solids with closed periodic B-spline surfaces and omitted negative-X placement reference directions to import with valid bounds, outward normals, and closed seams
  So that sculpted rotational geometry from external CAD systems tessellates accurately without degenerate normals or missing faces

  Scenario: Importing a STEP solid with a closed periodic B-spline surface and negative-X omitted-reference placement produces outward normals and closed periodic seams
    Given a variable "len_x" with an arbitrary value between 32 and 56
    And a variable "radius" with an arbitrary value between 10 and 18
    And a periodic closed B-spline STEP sleeve file of length $len_x mm and radius $radius mm with a negative-X omitted-reference placement on disk
    When I import the periodic B-spline STEP file
    Then the periodic B-spline STEP sleeve has bounding dimensions $len_x by $(2 * radius) by $(2 * radius) mm with outward surface normals and a closed periodic seam

  Scenario: Importing a slanted-cap closed periodic B-spline STEP tube unwraps its non-planar periodic seam with matching bounds
    Given a variable "height" with an arbitrary value between 22 and 34
    And a variable "radius" with an arbitrary value between 9 and 14
    And a slanted-cap periodic closed B-spline STEP tube file of height $height mm and radius $radius mm on disk
    When I import the slanted-cap periodic B-spline STEP tube file
    Then the slanted-cap periodic B-spline STEP tube has radial span $(2 * radius) mm, finite height above $height mm, and non-planar periodic tessellation
