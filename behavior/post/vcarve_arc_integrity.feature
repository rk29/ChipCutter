@ignore @post @vcarve @backplot
Feature: V-Carve Arc Integrity and Controller-Safe G-Code Output
  As a CNC Machinist
  I want flat-depth V-Carve programs over curved lettering and artwork to post without unexpected full-circle arcs across controller dialects and units, and standalone backplot to flag unsafe arc geometry
  So that real CNC controllers never cut runaway crop circles into a workpiece

  Scenario Outline: Flat-depth V-Carve over curved outline text posts without unexpected full-circle arcs for <dialect> in <units>
    Given a variable "carve_depth" with an arbitrary value between 1.5 and 3.0
    And a pure-2d setup with curved outline text artwork on rectangular-box stock
    And a flat-depth v-carve operation with carve depth $carve_depth mm and a v-bit cutter
    And the active post-processor dialect is <dialect> outputting <units> units
    And toolpaths have been generated for the setup
    When I post G-code for the setup
    And I run standalone G-code backplot verification on the posted program
    Then the posted G-code contains zero implicit full-circle arc moves
    And every posted cutting move stays within the curved artwork bounds plus cutter radius
    And standalone backplot reports zero arc-geometry warnings

    Examples:
      | dialect  | units  |
      | carvera  | metric |
      | carvera  | inch   |
      | grbl     | metric |
      | grbl     | inch   |
      | linuxcnc | metric |
      | linuxcnc | inch   |

  Scenario: Controller profiles emit incremental arc-center mode headers only on supporting dialects
    Given a pure-2d setup with curved outline text artwork on rectangular-box stock
    And a flat-depth v-carve operation with a v-bit cutter
    And toolpaths have been generated for the setup
    When I post G-code for the linuxcnc dialect
    Then the posted G-code header includes an incremental arc-center mode code G91.1

  Scenario: Standard GRBL post-processor omits unsupported G91.1 arc-center mode headers
    Given a pure-2d setup with curved outline text artwork on rectangular-box stock
    And a flat-depth v-carve operation with a v-bit cutter
    And toolpaths have been generated for the setup
    When I post G-code for the grbl dialect
    Then the posted G-code header omits G91.1

  Scenario Outline: Standalone G-code backplot flags <fault> in an external G-code program
    Given an external G-code file on disk containing a <fault> arc move
    When I run standalone G-code backplot verification on the external G-code file
    Then standalone backplot reports a <diagnostic> arc warning

    Examples:
      | fault                    | diagnostic               |
      | endpoint-radius-mismatch | arc-radius-mismatch      |
      | excessive-radius-sweep   | arc-wraparound-risk      |
      | collapsed-endpoint-arc   | implicit-full-circle-arc |
