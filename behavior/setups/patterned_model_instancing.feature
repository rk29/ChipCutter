@setups @multimodel
Feature: Patterned Part Model Instancing and Mirroring
  As a CNC Machinist
  I want to create rectangular arrays, polar circular arrays, and mirrored part instances inside a setup without duplicating source CAD files, update or clear patterns cleanly, and receive clear errors for invalid pattern parameters
  So that multi-up production batches and left-right mirror pairs can be laid out accurately and machined gouge-free on shared stock

  @ignore
  Scenario: Create a two-dimensional rectangular array of part instances with defined spacing and generate gouge-free toolpaths across all instances
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    When I create a rectangular array of part instances with generated row and column counts and positive spacing
    And I generate toolpaths for the setup
    And I run setup stock simulation
    Then the setup contains every rectangular-array part instance at the configured grid spacing
    And every setup operation produces a valid toolpath covering all patterned part instances
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Create a polar circular array of rotated part instances around a center point and update or clear the pattern cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a polar circular array of part instances rotated around a center point
    And I update the polar array count and angular span
    And I clear the part pattern back to the source part
    Then the polar array initially places each rotated part instance evenly around the center point
    And updating the polar array adjusts the placed instances to match the updated count and span
    And clearing the pattern removes all derived instances while preserving the source part placement

  @ignore
  Scenario: Create a mirrored part instance across an axis with valid outward geometry and generate gouge-free toolpaths
    Given an asymmetric 3D part model placed in a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    When I create a mirrored part instance across the symmetry axis
    And I generate toolpaths for the setup
    And I run setup stock simulation
    Then the mirrored part instance reflects the source geometry across the symmetry axis with valid outward surfaces
    And every setup operation produces a valid toolpath covering both the source and mirrored part instances
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Reject invalid pattern counts or negative spacings cleanly without altering existing part placements
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to create a part pattern with an invalid instance count or negative spacing
    Then the invalid part pattern request is rejected with a clear error without modifying existing placements
