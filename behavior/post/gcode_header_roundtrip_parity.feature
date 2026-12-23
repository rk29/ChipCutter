@post @backplot
Feature: Canonical G-Code Structured Header Schema and Lossless Backplot Round-Trips
  As a CNC Machinist
  I want posted G-code headers to encode every cutter kind, inch dimension, and fixture datum pin using one shared format parsed identically by standalone G-code backplot
  So that specialty undercut cutters, inch programs, and fixture-plate setups round-trip without misclassification or double-scaling

  @ignore
  Scenario Outline: Posting and backplotting a <cutter> program preserves exact cutter kind and diameter
    Given a variable "dia" with an arbitrary value between 6.0 and 12.0
    And a 3-axis setup with a <cutter> cutter of diameter $dia mm
    And a compatible cutting operation with generated toolpaths
    When I post G-code for the setup
    And I run standalone G-code backplot verification on the posted program
    Then the resolved backplot cutter has kind <cutter>
    And the resolved backplot cutter has cutting diameter $dia mm within 0.01 mm

    Examples:
      | cutter          |
      | thread-mill     |
      | lollipop-cutter |
      | slot-mill       |
      | dovetail-cutter |

  @ignore
  Scenario: Posting and backplotting an inch program preserves stock dimensions and safe Z heights
    Given a variable "stock_x_in" with an arbitrary value between 2.0 and 4.0
    And a variable "stock_y_in" with an arbitrary value between 2.0 and 4.0 that is not equal to $stock_x_in
    And a 3-axis setup with fixed rectangular stock of $stock_x_in inches by $stock_y_in inches
    And an inch-output post-processor profile with generated toolpaths
    When I post G-code for the setup
    And I run standalone G-code backplot verification on the posted program
    Then standalone backplot extracts stock width $stock_x_in inches and depth $stock_y_in inches within 0.01 mm
    And standalone backplot extracts safe clearance and retract Z heights matching the posted inch header within 0.01 mm

  @ignore
  Scenario: Posting a fixture-plate datum-pin setup emits a single WCS Zero header preserved by backplot
    Given a 3-axis setup with a modular fixture plate and an anchored dowel datum pin
    And a 2d-pocket operation with generated toolpaths
    When I post G-code for the setup
    And I run standalone G-code backplot verification on the posted program
    Then the posted G-code header contains exactly 1 WCS Zero comment line
    And standalone backplot preserves the datum-pin WCS Zero header description
