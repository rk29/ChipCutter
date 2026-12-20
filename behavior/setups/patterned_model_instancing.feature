@setups @multimodel
Feature: Patterned Part Model Instancing and Mirroring
  As a CNC Machinist
  I want to create rectangular arrays, polar circular arrays, and mirrored part instances inside a setup without duplicating source CAD files, update or clear patterns cleanly, and receive clear errors for invalid pattern parameters
  So that multi-up production batches and left-right mirror pairs can be laid out accurately and machined gouge-free on shared stock

  Scenario: Create a two-dimensional rectangular array of part instances with explicit spacing
    Given a variable "gap_x" with an arbitrary value between 10 and 16
    And a variable "gap_y" with an arbitrary value between 10 and 16 that is not equal to $gap_x
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a rectangular array of part instances with X gap $gap_x mm and Y gap $gap_y mm
    Then the setup contains every rectangular-array part instance spaced along X by part width plus $gap_x mm and along Y by part depth plus $gap_y mm

  Scenario: Generate gouge-free toolpaths across all instances of a rectangular part array
    Given a variable "gap_x" with an arbitrary value between 10 and 16
    And a variable "gap_y" with an arbitrary value between 10 and 16 that is not equal to $gap_x
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And a rectangular array of part instances created with X gap $gap_x mm and Y gap $gap_y mm
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then every setup operation produces a valid toolpath covering all patterned part instances
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Create a polar circular array of rotated part instances around a center point
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a polar circular array of part instances rotated around a center point
    Then the polar array places each rotated part instance evenly around the center point

  Scenario: Update the instance count and angular span of an existing polar circular array
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a polar circular array of part instances rotated around a center point
    When I update the polar array count and angular span
    Then updating the polar array adjusts the placed instances to match the updated count and span

  Scenario: Clear an existing polar circular array back to the single source part placement
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a polar circular array of part instances rotated around a center point
    When I clear the part pattern back to the source part
    Then the setup contains no derived pattern instances
    And the source part placement remains at its original position and orientation

  Scenario: Create a mirrored part instance across an axis with valid outward geometry
    Given an asymmetric 3D part model placed in a 3-axis setup with rectangular-box stock
    When I create a mirrored part instance across the symmetry axis
    Then the mirrored part instance reflects the source geometry across the symmetry axis with valid outward surfaces

  Scenario: Generate gouge-free toolpaths covering both a source part and its mirrored instance
    Given an asymmetric 3D part model placed in a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And a mirrored part instance created across the symmetry axis
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then every setup operation produces a valid toolpath covering both the source and mirrored part instances
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: Reject an invalid rectangular part pattern without altering existing part placements
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to create a rectangular part pattern with <pattern_fault>
    Then the part pattern request fails with a <pattern_fault> error without modifying existing placements

    Examples:
      | pattern_fault      |
      | non-positive-count |
      | negative-spacing   |
