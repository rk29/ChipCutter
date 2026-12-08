@project @bundle
Feature: Portable Project Bundles
  As a CNC Machinist
  I want to pack and unpack self-contained portable .chipz bundles safely while rejecting corrupted or malicious archives
  So that I can share complete projects across shop computers without losing models, sketches, or custom machine and post profiles

  Scenario: Packing and unpacking a portable project bundle preserves models, sketches, and custom machine or post profiles
    Given a saved project on disk with a CAD model, a sketch, a custom post-processor profile, and a custom machine profile
    When I pack the project into a portable .chipz bundle and unpack it into a new directory
    And I validate the project
    Then the unpacked bundle preserves the CAD model, sketch, custom post-processor profile, and custom machine profile
    And project validation reports zero errors

  Scenario: Unpacking a corrupted or path-traversal portable project bundle is rejected with a clear error
    Given corrupted and path-traversal portable .chipz bundles on disk
    When I attempt to unpack the invalid portable .chipz bundles
    Then attempting to unpack rejects the corrupted portable .chipz bundle with a clear error
    And attempting to unpack rejects the path-traversal portable .chipz bundle with a clear error
